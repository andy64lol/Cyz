use crate::ast::*;
use cranelift_codegen::ir::{
    AbiParam, Function as ClifFunction, InstBuilder, Signature, UserFuncName, Value,
    condcodes::IntCC,
    types::{self, I64},
};
use cranelift_codegen::settings::Configurable;
use cranelift_codegen::{isa, settings};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use target_lexicon::Triple;

#[derive(Clone)]
struct SignatureInfo {
    params: Vec<Type>,
    ret: Type,
    variadic: bool,
}

pub fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => "unsupported",
    }
}

pub fn generate(program: &Program, arch: &str) -> Result<Vec<u8>, String> {
    if !matches!(arch, "x86_64" | "aarch64") {
        return Err(format!("native backend does not support target '{}'", arch));
    }

    let triple = Triple::from_str(&format!("{arch}-unknown-linux-gnu"))
        .map_err(|e| format!("invalid native target: {e}"))?;
    let isa_builder = isa::lookup(triple).map_err(|e| format!("target is unavailable: {e}"))?;
    let mut settings_builder = settings::builder();
    settings_builder
        .set("is_pic", "true")
        .map_err(|e| format!("could not configure native target: {e}"))?;
    let isa = isa_builder
        .finish(settings::Flags::new(settings_builder))
        .map_err(|e| format!("could not initialize native target: {e}"))?;
    let builder = ObjectBuilder::new(isa, "cyz", default_libcall_names())
        .map_err(|e| format!("could not initialize object writer: {e}"))?;
    let mut module = ObjectModule::new(builder);

    let mut signatures = HashMap::new();
    for item in &program.items {
        match item {
            Item::Function(f) => {
                if f.is_async || !f.generics.is_empty() {
                    return Err(format!(
                        "native backend does not support async or generic function '{}'",
                        f.name
                    ));
                }
                ensure_type(&f.ret_type)?;
                let params = f.params.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
                for ty in &params {
                    ensure_type(ty)?;
                }
                signatures.insert(
                    f.name.clone(),
                    SignatureInfo {
                        params,
                        ret: f.ret_type.clone(),
                        variadic: false,
                    },
                );
            }
            Item::Extern(e) => {
                if e.abi != "C" {
                    return Err(format!(
                        "native backend supports only extern \"C\" declarations (found \"{}\")",
                        e.abi
                    ));
                }
                ensure_type(&e.ret_type)?;
                let params = e.params.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
                for ty in &params {
                    ensure_type(ty)?;
                }
                signatures.insert(
                    e.name.clone(),
                    SignatureInfo {
                        params,
                        ret: e.ret_type.clone(),
                        variadic: e.is_variadic,
                    },
                );
            }
            Item::Include(..) => {
                return Err("native backend does not support include declarations yet; declare C ABI functions with extern \"C\"".into());
            }
            _ => {
                return Err(
                    "native backend currently supports only functions and extern declarations"
                        .into(),
                );
            }
        }
    }

    if !program.items.iter().any(|i| matches!(i, Item::Function(_))) {
        return Err("native backend found no functions to compile".into());
    }

    let mut function_ids = HashMap::new();
    let mut declared = HashSet::new();
    for item in &program.items {
        let name = match item {
            Item::Function(f) => &f.name,
            Item::Extern(e) => &e.name,
            _ => continue,
        };
        if !declared.insert(name.clone()) {
            continue;
        }
        let signature = &signatures[name];
        let linkage = if program
            .items
            .iter()
            .any(|item| matches!(item, Item::Function(f) if f.name == *name))
        {
            Linkage::Export
        } else {
            Linkage::Import
        };
        let sig = clif_signature(&module, signature)?;
        let func_id = module
            .declare_function(name, linkage, &sig)
            .map_err(|e| format!("could not declare function '{name}': {e}"))?;
        function_ids.insert(name.clone(), func_id);
    }

    for item in &program.items {
        if let Item::Function(function) = item {
            let id = function_ids[&function.name];
            let mut context = module.make_context();
            context.func = ClifFunction::with_name_signature(
                UserFuncName::user(0, id.as_u32()),
                clif_signature(&module, &signatures[&function.name])?,
            );
            let mut builder_context = FunctionBuilderContext::new();
            {
                let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
                let emitted = {
                    let mut compiler = FunctionCompiler {
                        builder: &mut builder,
                        module: &mut module,
                        function_ids: &function_ids,
                        signatures: &signatures,
                        function,
                        scopes: vec![HashMap::new()],
                    };
                    compiler.emit()
                };
                emitted?;
                builder.seal_all_blocks();
                builder.finalize(module.target_config());
            }
            module
                .define_function(id, &mut context)
                .map_err(|e| format!("could not compile function '{}': {e}", function.name))?;
            module.clear_context(&mut context);
        }
    }

    module
        .finish()
        .emit()
        .map_err(|e| format!("could not write native object file: {e}"))
}

fn clif_signature(module: &ObjectModule, signature: &SignatureInfo) -> Result<Signature, String> {
    let mut sig = module.make_signature();
    for ty in &signature.params {
        sig.params.push(AbiParam::new(clif_type(
            ty,
            module.target_config().pointer_type(),
        )?));
    }
    if signature.ret != Type::Void {
        sig.returns.push(AbiParam::new(clif_type(
            &signature.ret,
            module.target_config().pointer_type(),
        )?));
    }
    Ok(sig)
}

fn clif_type(
    ty: &Type,
    pointer_type: cranelift_codegen::ir::Type,
) -> Result<cranelift_codegen::ir::Type, String> {
    match ty {
        Type::Bool | Type::Uint8 | Type::Int8 => Ok(types::I8),
        Type::Int16 | Type::Uint16 => Ok(types::I16),
        Type::Int32 | Type::Uint32 => Ok(types::I32),
        Type::Int64 | Type::Uint64 => Ok(types::I64),
        Type::Ptr(_) => Ok(pointer_type),
        Type::Named(name) if name == "int" => Ok(types::I32),
        Type::Void => Err("void is only supported as a return type".into()),
        _ => Err(format!("native backend does not support type {:?}", ty)),
    }
}

fn ensure_type(ty: &Type) -> Result<(), String> {
    match ty {
        Type::Void
        | Type::Bool
        | Type::Int8
        | Type::Int16
        | Type::Int32
        | Type::Int64
        | Type::Uint8
        | Type::Uint16
        | Type::Uint32
        | Type::Uint64
        | Type::Ptr(_) => Ok(()),
        Type::Named(name) if name == "int" => Ok(()),
        _ => Err(format!("native backend does not support type {:?}", ty)),
    }
}

fn is_signed(ty: &Type) -> bool {
    matches!(ty, Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64)
        || matches!(ty, Type::Named(name) if name == "int")
}

fn is_unsigned(ty: &Type) -> bool {
    matches!(ty, Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64)
}

fn to_internal(builder: &mut FunctionBuilder, value: Value, ty: &Type) -> Value {
    let from = builder.func.dfg.value_type(value);
    if from == I64 {
        value
    } else if is_signed(ty) {
        builder.ins().sextend(I64, value)
    } else {
        builder.ins().uextend(I64, value)
    }
}

fn from_internal(
    builder: &mut FunctionBuilder,
    value: Value,
    ty: &Type,
    pointer_type: cranelift_codegen::ir::Type,
) -> Result<Value, String> {
    let target = clif_type(ty, pointer_type)?;
    if target == I64 {
        Ok(value)
    } else {
        Ok(builder.ins().ireduce(target, value))
    }
}

struct FunctionCompiler<'a, 'b> {
    builder: &'a mut FunctionBuilder<'b>,
    module: &'a mut ObjectModule,
    function_ids: &'a HashMap<String, FuncId>,
    signatures: &'a HashMap<String, SignatureInfo>,
    function: &'a Function,
    scopes: Vec<HashMap<String, (Variable, Type)>>,
}

impl FunctionCompiler<'_, '_> {
    fn is_unsigned_expr(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Ident(name) => self
                .lookup(name)
                .map(|(_, ty)| is_unsigned(&ty))
                .unwrap_or(false),
            ExprKind::Call(callee, _) => match &callee.kind {
                ExprKind::Ident(name) => self
                    .signatures
                    .get(name)
                    .map(|sig| is_unsigned(&sig.ret))
                    .unwrap_or(false),
                _ => false,
            },
            ExprKind::Group(inner) => self.is_unsigned_expr(inner),
            ExprKind::Binary(left, _, right) => {
                self.is_unsigned_expr(left) || self.is_unsigned_expr(right)
            }
            _ => false,
        }
    }

    fn emit(&mut self) -> Result<(), String> {
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
        self.builder.seal_block(entry);

        let params = self.builder.block_params(entry).to_vec();
        for ((ty, name, _), value) in self.function.params.iter().zip(params) {
            let variable = self.builder.declare_var(I64);
            let internal = to_internal(self.builder, value, ty);
            self.builder.def_var(variable, internal);
            self.scopes[0].insert(name.clone(), (variable, ty.clone()));
        }

        let terminated = self.emit_stmts(&self.function.body)?;
        if !terminated {
            if self.function.ret_type == Type::Void {
                self.builder.ins().return_(&[]);
            } else {
                let zero = self.builder.ins().iconst(I64, 0);
                let result = from_internal(
                    self.builder,
                    zero,
                    &self.function.ret_type,
                    self.module.target_config().pointer_type(),
                )?;
                self.builder.ins().return_(&[result]);
            }
        }
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<(Variable, Type)> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).cloned())
    }

    fn emit_stmts(&mut self, stmts: &[Stmt]) -> Result<bool, String> {
        for stmt in stmts {
            if self.emit_stmt(stmt)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn emit_scoped(&mut self, stmts: &[Stmt]) -> Result<bool, String> {
        self.scopes.push(HashMap::new());
        let result = self.emit_stmts(stmts);
        self.scopes.pop();
        result
    }

    fn emit_stmt(&mut self, stmt: &Stmt) -> Result<bool, String> {
        match stmt {
            Stmt::Return(expr, _) => {
                if let Some(expr) = expr {
                    let value = self.emit_expr(expr)?;
                    let result = from_internal(
                        self.builder,
                        value,
                        &self.function.ret_type,
                        self.module.target_config().pointer_type(),
                    )?;
                    self.builder.ins().return_(&[result]);
                } else {
                    self.builder.ins().return_(&[]);
                }
                Ok(true)
            }
            Stmt::VarDecl(v) if !v.is_global => {
                ensure_type(&v.ty)?;
                let value = if let Some(init) = &v.init {
                    self.emit_expr(init)?
                } else {
                    self.builder.ins().iconst(I64, 0)
                };
                let variable = self.builder.declare_var(I64);
                self.builder.def_var(variable, value);
                self.scopes
                    .last_mut()
                    .unwrap()
                    .insert(v.name.clone(), (variable, v.ty.clone()));
                Ok(false)
            }
            Stmt::Expr(expr) => {
                self.emit_expr(expr)?;
                Ok(false)
            }
            Stmt::Block(stmts, _) => self.emit_scoped(stmts),
            Stmt::If {
                cond,
                then_body,
                else_body,
                ..
            } => self.emit_if(cond, then_body, else_body.as_deref().unwrap_or(&[])),
            _ => Err(format!(
                "native backend does not support this statement in '{}'",
                self.function.name
            )),
        }
    }

    fn emit_if(
        &mut self,
        cond: &Expr,
        then_body: &[Stmt],
        else_body: &[Stmt],
    ) -> Result<bool, String> {
        let condition = self.emit_expr(cond)?;
        let truthy = self.builder.ins().icmp_imm_s(IntCC::NotEqual, condition, 0);
        let then_block = self.builder.create_block();
        let else_block = self.builder.create_block();
        let merge_block = self.builder.create_block();
        self.builder
            .ins()
            .brif(truthy, then_block, &[], else_block, &[]);

        self.builder.switch_to_block(then_block);
        self.builder.seal_block(then_block);
        let then_terminated = self.emit_scoped(then_body)?;
        if !then_terminated {
            self.builder.ins().jump(merge_block, &[]);
        }

        self.builder.switch_to_block(else_block);
        self.builder.seal_block(else_block);
        let else_terminated = self.emit_scoped(else_body)?;
        if !else_terminated {
            self.builder.ins().jump(merge_block, &[]);
        }

        if then_terminated && else_terminated {
            Ok(true)
        } else {
            self.builder.switch_to_block(merge_block);
            self.builder.seal_block(merge_block);
            Ok(false)
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> Result<Value, String> {
        let value = match &expr.kind {
            ExprKind::Int(n) => self.builder.ins().iconst(I64, *n as i64),
            ExprKind::UInt(n) => self.builder.ins().iconst(I64, *n as i64),
            ExprKind::Bool(b) => self.builder.ins().iconst(I64, i64::from(*b)),
            ExprKind::Char(c) => self.builder.ins().iconst(I64, *c as i64),
            ExprKind::Ident(name) => {
                let (variable, _) = self
                    .lookup(name)
                    .ok_or_else(|| format!("native backend cannot resolve variable '{}'", name))?;
                self.builder.use_var(variable)
            }
            ExprKind::Group(inner) => return self.emit_expr(inner),
            ExprKind::Unary(UnOp::Neg, inner) => {
                let value = self.emit_expr(inner)?;
                self.builder.ins().ineg(value)
            }
            ExprKind::Unary(UnOp::Not, inner) => {
                let value = self.emit_expr(inner)?;
                let result = self.builder.ins().icmp_imm_s(IntCC::Equal, value, 0);
                self.builder.ins().uextend(I64, result)
            }
            ExprKind::Binary(left, op, right) => return self.emit_binary(left, op, right),
            ExprKind::Assign(lhs, rhs) => {
                let ExprKind::Ident(name) = &lhs.kind else {
                    return Err("native backend supports assignment to local variables only".into());
                };
                let (variable, _) = self
                    .lookup(name)
                    .ok_or_else(|| format!("native backend cannot resolve variable '{}'", name))?;
                let value = self.emit_expr(rhs)?;
                self.builder.def_var(variable, value);
                value
            }
            ExprKind::Call(callee, args) => return self.emit_call(callee, args),
            _ => {
                return Err(format!(
                    "native backend does not support this expression in '{}'",
                    self.function.name
                ));
            }
        };
        Ok(value)
    }

    fn emit_binary(&mut self, left: &Expr, op: &BinOp, right: &Expr) -> Result<Value, String> {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.emit_logical(left, op, right);
        }
        let unsigned = self.is_unsigned_expr(left) || self.is_unsigned_expr(right);
        let lhs = self.emit_expr(left)?;
        let rhs = self.emit_expr(right)?;
        let value = match op {
            BinOp::Add => self.builder.ins().iadd(lhs, rhs),
            BinOp::Sub => self.builder.ins().isub(lhs, rhs),
            BinOp::Mul => self.builder.ins().imul(lhs, rhs),
            BinOp::Div if unsigned => self.builder.ins().udiv(lhs, rhs),
            BinOp::Div => self.builder.ins().sdiv(lhs, rhs),
            BinOp::Mod if unsigned => self.builder.ins().urem(lhs, rhs),
            BinOp::Mod => self.builder.ins().srem(lhs, rhs),
            BinOp::Eq => self.builder.ins().icmp(IntCC::Equal, lhs, rhs),
            BinOp::Ne => self.builder.ins().icmp(IntCC::NotEqual, lhs, rhs),
            BinOp::Lt if unsigned => self.builder.ins().icmp(IntCC::UnsignedLessThan, lhs, rhs),
            BinOp::Le if unsigned => {
                self.builder
                    .ins()
                    .icmp(IntCC::UnsignedLessThanOrEqual, lhs, rhs)
            }
            BinOp::Gt if unsigned => self
                .builder
                .ins()
                .icmp(IntCC::UnsignedGreaterThan, lhs, rhs),
            BinOp::Ge if unsigned => {
                self.builder
                    .ins()
                    .icmp(IntCC::UnsignedGreaterThanOrEqual, lhs, rhs)
            }
            BinOp::Lt => self.builder.ins().icmp(IntCC::SignedLessThan, lhs, rhs),
            BinOp::Le => self
                .builder
                .ins()
                .icmp(IntCC::SignedLessThanOrEqual, lhs, rhs),
            BinOp::Gt => self.builder.ins().icmp(IntCC::SignedGreaterThan, lhs, rhs),
            BinOp::Ge => self
                .builder
                .ins()
                .icmp(IntCC::SignedGreaterThanOrEqual, lhs, rhs),
            BinOp::And | BinOp::Or => unreachable!(),
        };
        if matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        ) {
            Ok(self.builder.ins().uextend(I64, value))
        } else {
            Ok(value)
        }
    }

    fn emit_logical(&mut self, left: &Expr, op: &BinOp, right: &Expr) -> Result<Value, String> {
        let lhs = self.emit_expr(left)?;
        let cond = self.builder.ins().icmp_imm_s(IntCC::NotEqual, lhs, 0);
        let rhs_block = self.builder.create_block();
        let short_block = self.builder.create_block();
        let merge_block = self.builder.create_block();
        let result_param = self.builder.append_block_param(merge_block, I64);
        if matches!(op, BinOp::And) {
            self.builder
                .ins()
                .brif(cond, rhs_block, &[], short_block, &[]);
        } else {
            self.builder
                .ins()
                .brif(cond, short_block, &[], rhs_block, &[]);
        }

        self.builder.switch_to_block(short_block);
        self.builder.seal_block(short_block);
        let short_value = self
            .builder
            .ins()
            .iconst(I64, i64::from(matches!(op, BinOp::Or)));
        self.builder.ins().jump(merge_block, &[short_value.into()]);

        self.builder.switch_to_block(rhs_block);
        self.builder.seal_block(rhs_block);
        let rhs = self.emit_expr(right)?;
        let rhs = self.builder.ins().icmp_imm_s(IntCC::NotEqual, rhs, 0);
        let rhs = self.builder.ins().uextend(I64, rhs);
        self.builder.ins().jump(merge_block, &[rhs.into()]);

        self.builder.switch_to_block(merge_block);
        self.builder.seal_block(merge_block);
        Ok(result_param)
    }

    fn emit_call(&mut self, callee: &Expr, args: &[Expr]) -> Result<Value, String> {
        let ExprKind::Ident(name) = &callee.kind else {
            return Err("native backend supports calls to named functions only".into());
        };
        let signature = self
            .signatures
            .get(name)
            .ok_or_else(|| format!("native backend cannot resolve function '{}'", name))?;
        if signature.variadic {
            return Err(format!(
                "native backend does not support variadic call '{}'",
                name
            ));
        }
        if args.len() != signature.params.len() {
            return Err(format!(
                "native backend argument count mismatch for '{}'",
                name
            ));
        }
        let pointer_type = self.module.target_config().pointer_type();
        let mut values = Vec::with_capacity(args.len());
        for (arg, ty) in args.iter().zip(&signature.params) {
            let value = self.emit_expr(arg)?;
            values.push(from_internal(self.builder, value, ty, pointer_type)?);
        }
        let func_id = self.function_ids[name];
        let func_ref = self.module.declare_func_in_func(func_id, self.builder.func);
        let call = self.builder.ins().call(func_ref, &values);
        if signature.ret == Type::Void {
            Ok(self.builder.ins().iconst(I64, 0))
        } else {
            let value = self.builder.inst_results(call)[0];
            Ok(to_internal(self.builder, value, &signature.ret))
        }
    }
}
