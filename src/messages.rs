//! Translation keys and user-facing messages.
//!
//! All user-facing diagnostic, error, warning, and CLI strings are centralized here.
//! Keys are stable identifiers; values can be localized by providing alternate catalogs.
#![allow(dead_code)]

pub mod keys {
    // CLI
    pub const CLI_USAGE: &str = "cli.usage";
    pub const CLI_OPT_O: &str = "cli.opt.o";
    pub const CLI_OPT_C: &str = "cli.opt.c";
    pub const CLI_OPT_SHARED: &str = "cli.opt.shared";
    pub const CLI_OPT_EMIT_C: &str = "cli.opt.emit_c";
    pub const CLI_UNKNOWN_OPTION: &str = "cli.unknown_option";
    pub const CLI_FAILED_READ: &str = "cli.failed_read";
    pub const CLI_FAILED_WRITE: &str = "cli.failed_write";
    pub const CLI_FAILED_RUN_CC: &str = "cli.failed_run_cc";
    pub const CLI_WROTE: &str = "cli.wrote";

    // Diagnostics
    pub const DIAG_ERROR: &str = "diag.error";
    pub const DIAG_NOTE: &str = "diag.note";

    // Lexer
    pub const LEX_UNTERMINATED_BLOCK_COMMENT: &str = "lex.unterminated_block_comment";
    pub const LEX_UNTERMINATED_STRING: &str = "lex.unterminated_string";
    pub const LEX_UNTERMINATED_CHAR: &str = "lex.unterminated_char";
    pub const LEX_UNEXPECTED_CHAR: &str = "lex.unexpected_char";

    // Parser
    pub const PARSE_EXPECTED: &str = "parse.expected";
    pub const PARSE_EXPECTED_IDENT: &str = "parse.expected_ident";
    pub const PARSE_UNEXPECTED_IN_INCLUDE: &str = "parse.unexpected_in_include";
    pub const PARSE_EXPECTED_TYPE: &str = "parse.expected_type";
    pub const PARSE_UNEXPECTED_TOKEN_EXPR: &str = "parse.unexpected_token_expr";
    pub const PARSE_BAD_INT: &str = "parse.bad_int";
    pub const PARSE_BAD_FLOAT: &str = "parse.bad_float";

    // Codegen/includes
    pub const CG_COULD_NOT_FIND_INCLUDE: &str = "codegen.could_not_find_include";
    pub const CG_FAILED_READ: &str = "codegen.failed_read";

    // Semantic
    pub const SEMA_DUPLICATE_GLOBAL: &str = "sema.duplicate_global";
    pub const SEMA_DUPLICATE_SCOPE: &str = "sema.duplicate_scope";
    pub const SEMA_DUPLICATE_DECL: &str = "sema.duplicate_decl";
    pub const SEMA_MUST_DESTROY: &str = "sema.must_destroy";
    pub const SEMA_DECLARED_HERE: &str = "sema.declared_here";
    pub const SEMA_TYPE_MISMATCH: &str = "sema.type_mismatch";
    pub const SEMA_NO_IMPLICIT_CONVERSIONS: &str = "sema.no_implicit_conversions";
    pub const SEMA_MISSING_RETURN: &str = "sema.missing_return";
    pub const SEMA_RETURN_OUTSIDE_FUNCTION: &str = "sema.return_outside_function";
    pub const SEMA_INVALID_PTR_REF_TARGET_TYPE: &str = "sema.invalid_ptr_ref_target_type";
    pub const SEMA_INVALID_PTR_REF_TARGET: &str = "sema.invalid_ptr_ref_target";
    pub const SEMA_INVALID_PTR_REF_TARGET_NOTE: &str = "sema.invalid_ptr_ref_target_note";
    pub const SEMA_INVALID_PTR_REF_TARGET_EXPECT_IDENT: &str = "sema.invalid_ptr_ref_target_expect_ident";
    pub const SEMA_CANNOT_DESTROY_OUTSIDE_SCOPE: &str = "sema.cannot_destroy_outside_scope";
    pub const SEMA_CANNOT_DESTROY_NOT_FOUND: &str = "sema.cannot_destroy_not_found";
    pub const SEMA_UNPTR_TYPE_MISMATCH: &str = "sema.unptr_type_mismatch";
    pub const SEMA_UNPTR_TARGET_MISMATCH: &str = "sema.unptr_target_mismatch";
    pub const SEMA_UNPTR_TARGET_EXPECT_IDENT: &str = "sema.unptr_target_expect_ident";
    pub const SEMA_PTR_ALREADY_DESTROYED: &str = "sema.ptr_already_destroyed";
    pub const SEMA_UNREF_TYPE_MISMATCH: &str = "sema.unref_type_mismatch";
    pub const SEMA_UNREF_TARGET_MISMATCH: &str = "sema.unref_target_mismatch";
    pub const SEMA_UNREF_TARGET_EXPECT_IDENT: &str = "sema.unref_target_expect_ident";
    pub const SEMA_REF_ALREADY_DESTROYED: &str = "sema.ref_already_destroyed";
    pub const SEMA_WRONG_DESTROY_USE_UNPTR: &str = "sema.wrong_destroy_use_unptr";
    pub const SEMA_WRONG_DESTROY_USE_UNREF: &str = "sema.wrong_destroy_use_unref";
    pub const SEMA_NOT_A_POINTER_OR_REF: &str = "sema.not_a_pointer_or_ref";
    pub const SEMA_VAR_NOT_ACCESSIBLE_NESTED: &str = "sema.var_not_accessible_nested";
    pub const SEMA_VAR_NOT_ACCESSIBLE_NESTED_NOTE: &str = "sema.var_not_accessible_nested_note";
    pub const SEMA_UNDEFINED_VAR: &str = "sema.undefined_var";
    pub const SEMA_USED_BEFORE_ASSIGNMENT: &str = "sema.used_before_assignment";
    pub const SEMA_INVALID_CAST: &str = "sema.invalid_cast";
    pub const SEMA_CANNOT_ASSIGN_CONST: &str = "sema.cannot_assign_const";
    pub const SEMA_INVALID_ASSIGN_TARGET: &str = "sema.invalid_assign_target";
    pub const SEMA_ARITH_TYPE_MISMATCH: &str = "sema.arith_type_mismatch";
    pub const SEMA_CMP_TYPE_MISMATCH: &str = "sema.cmp_type_mismatch";
    pub const SEMA_LOGICAL_BOOL_REQUIRED: &str = "sema.logical_bool_required";
    pub const SEMA_NEG_NUMERIC_REQUIRED: &str = "sema.neg_numeric_required";
    pub const SEMA_NOT_BOOL_REQUIRED: &str = "sema.not_bool_required";
    pub const SEMA_FUNC_ARITY: &str = "sema.func_arity";
    pub const SEMA_PTR_REF_SAME_SCOPE: &str = "sema.ptr_ref_same_scope";
    pub const SEMA_PTR_REF_NOT_MEANINGFULLY_USED: &str = "sema.ptr_ref_not_meaningfully_used";
}

// --- CLI ---
pub fn cli_usage() -> &'static str { "Usage: cyz <file.cyz> [options]" }
pub fn cli_opt_o() -> &'static str { "  -o <file>      Output file (default: a.out, or <input>.o with -c, or <input>.so with -shared)" }
pub fn cli_opt_c() -> &'static str { "  -c             Compile only, produce object file (.o)" }
pub fn cli_opt_shared() -> &'static str { "  -shared        Produce shared library (.so)" }
pub fn cli_opt_emit_c() -> &'static str { "  --emit-c       Emit generated C source and stop" }
pub fn cli_unknown_option(opt: &str) -> String { format!("Unknown option: {}", opt) }
pub fn cli_failed_read(path: &str, err: impl std::fmt::Display) -> String { format!("Failed to read '{}': {}", path, err) }
pub fn cli_failed_write(path: &str, err: impl std::fmt::Display) -> String { format!("Failed to write '{}': {}", path, err) }
pub fn cli_failed_run_cc(err: impl std::fmt::Display) -> String { format!("Failed to run C compiler: {}", err) }
pub fn cli_wrote(path: &str) -> String { format!("Wrote {}", path) }

// --- Diagnostics ---
pub fn diag_error() -> &'static str { "error" }
pub fn diag_note() -> &'static str { "note" }

// --- Lexer ---
pub fn lex_unterminated_block_comment() -> &'static str { "Unterminated block comment" }
pub fn lex_unterminated_string() -> &'static str { "Unterminated string literal" }
pub fn lex_unterminated_char() -> &'static str { "Unterminated char literal" }
pub fn lex_unexpected_char(ch: char) -> String { format!("Unexpected character '{}'", ch) }

// --- Parser ---
pub fn parse_expected(expected: &str, got: &str) -> String { format!("Expected {}, got {}", expected, got) }
pub fn parse_expected_ident(got: &str) -> String { format!("Expected identifier, got {}", got) }
pub fn parse_unexpected_in_include(got: &str) -> String { format!("Unexpected in include: {}", got) }
pub fn parse_expected_type(got: &str) -> String { format!("Expected type, got {}", got) }
pub fn parse_unexpected_token_expr(got: &str) -> String { format!("Unexpected token in expression: {}", got) }
pub fn parse_bad_int(s: &str) -> String { format!("bad int {}", s) }
pub fn parse_bad_float(s: &str) -> String { format!("bad float {}", s) }

// --- Codegen/includes ---
pub fn codegen_could_not_find_include(name: &str) -> String { format!("Could not find included file: {}", name) }
pub fn codegen_failed_read(name: &str, err: impl std::fmt::Display) -> String { format!("Failed to read {}: {}", name, err) }

// --- Semantic ---
pub fn sema_duplicate_global(name: &str) -> String { format!("Duplicate global declaration '{}'", name) }
pub fn sema_duplicate_scope(name: &str) -> String { format!("Duplicate declaration '{}' in the same scope", name) }
pub fn sema_duplicate_decl(name: &str) -> String { format!("Duplicate declaration '{}'", name) }
pub fn sema_must_destroy(kind: &str, name: &str) -> String { format!("{} '{}' must be explicitly destroyed before leaving scope", kind, name) }
pub fn sema_declared_here(filename: &str, line: usize, col: usize) -> String { format!("Declared here: {}:{}:{}", filename, line, col) }
pub fn sema_type_mismatch(ctx: &str, expected: &str, got: &str) -> String { format!("Type mismatch in {}: expected {}, got {}", ctx, expected, got) }
pub fn sema_no_implicit_conversions() -> &'static str { "Cyz requires exact static types with no implicit conversions" }
pub fn sema_missing_return(expected: &str) -> String { format!("Missing return value, expected {}", expected) }
pub fn sema_return_outside_function() -> &'static str { "Return statement outside of function" }
pub fn sema_invalid_ptr_ref_target_type(name: &str, target_ty: &str, declared_ty: &str) -> String { format!("Pointer/reference target type mismatch: target '{}' has type {}, but {} was specified", name, target_ty, declared_ty) }
pub fn sema_invalid_ptr_ref_target(name: &str) -> String { format!("Invalid pointer/reference target '{}'", name) }
pub fn sema_invalid_ptr_ref_target_note() -> &'static str { "Target must be an accessible variable in scope" }
pub fn sema_invalid_ptr_ref_target_expect_ident() -> &'static str { "Invalid pointer/reference target: expected a variable identifier" }
pub fn sema_cannot_destroy_outside_scope(kind: &str, name: &str) -> String { format!("Cannot destroy {} '{}' outside of a scope", kind, name) }
pub fn sema_cannot_destroy_not_found(kind: &str, name: &str) -> String { format!("Cannot destroy {} '{}': not found in current scope or not accessible", kind, name) }
pub fn sema_unptr_type_mismatch(name: &str, actual: &str, specified: &str) -> String { format!("unptr type mismatch for '{}': pointer has type {}, unptr specifies {}", name, actual, specified) }
pub fn sema_unptr_target_mismatch(name: &str, expected: &str, got: &str) -> String { format!("unptr target mismatch for '{}': expected target '{}', got '{}'", name, expected, got) }
pub fn sema_unptr_target_expect_ident() -> &'static str { "unptr target must be the original variable identifier" }
pub fn sema_ptr_already_destroyed(name: &str) -> String { format!("Pointer '{}' is already destroyed", name) }
pub fn sema_unref_type_mismatch(name: &str, actual: &str, specified: &str) -> String { format!("unref type mismatch for '{}': reference has type {}, unref specifies {}", name, actual, specified) }
pub fn sema_unref_target_mismatch(name: &str, expected: &str, got: &str) -> String { format!("unref target mismatch for '{}': expected target '{}', got '{}'", name, expected, got) }
pub fn sema_unref_target_expect_ident() -> &'static str { "unref target must be the original variable identifier" }
pub fn sema_ref_already_destroyed(name: &str) -> String { format!("Reference '{}' is already destroyed", name) }
pub fn sema_wrong_destroy_use_unptr(name: &str) -> String { format!("'{}' is a pointer; use unptr to destroy it", name) }
pub fn sema_wrong_destroy_use_unref(name: &str) -> String { format!("'{}' is a reference; use unref to destroy it", name) }
pub fn sema_not_a_pointer_or_ref(name: &str, kind: &str) -> String { format!("'{}' is not a {}", name, kind) }
pub fn sema_var_not_accessible_nested(name: &str) -> String { format!("Variable '{}' is not accessible from nested scopes", name) }
pub fn sema_var_not_accessible_nested_note() -> &'static str { "In Cyz, ordinary variables declared in an outer scope cannot be accessed from inner/nested scopes; use 'global' for global visibility" }
pub fn sema_undefined_var(name: &str) -> String { format!("Undefined variable '{}'", name) }
pub fn sema_used_before_assignment(name: &str) -> String { format!("Variable '{}' may be used before assignment", name) }
pub fn sema_invalid_cast(from: &str, to: &str) -> String { format!("Invalid cast from {} to {}", from, to) }
pub fn sema_cannot_assign_const(name: &str) -> String { format!("Cannot assign to const variable '{}'", name) }
pub fn sema_invalid_assign_target() -> &'static str { "Invalid assignment target" }
pub fn sema_arith_type_mismatch(lt: &str, rt: &str) -> String { format!("Arithmetic operands must have the same numeric type, got {} and {}", lt, rt) }
pub fn sema_cmp_type_mismatch(lt: &str, rt: &str) -> String { format!("Comparison operands must have the same type, got {} and {}", lt, rt) }
pub fn sema_logical_bool_required() -> &'static str { "Logical operators require bool operands" }
pub fn sema_neg_numeric_required() -> &'static str { "Negation requires a numeric operand" }
pub fn sema_not_bool_required() -> &'static str { "Logical not requires a bool operand" }
pub fn sema_func_arity(name: &str, expected: usize, got: usize) -> String { format!("Function '{}' expects {} arguments, got {}", name, expected, got) }

pub fn sema_ptr_ref_same_scope(kind: &str, name: &str, target: &str) -> String { format!("{} '{}' must exist in the exact same scope as its target '{}'", kind, name, target) }
pub fn sema_ptr_ref_not_meaningfully_used(kind: &str, name: &str) -> String { format!("{} '{}' must be meaningfully used", kind, name) }
