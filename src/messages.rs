//! Translation keys and user-facing messages with runtime locale selection.
//!
//! All user-facing diagnostic, error, warning, and CLI strings are centralized here.
//! Keys are stable identifiers; values are localized through the catalogs below.
//!
//! Locale selection:
//! - `CYZ_LANG` environment variable, or `--lang <code>` on the command line
//! - supported locales: `en` (default), `es`
#![allow(dead_code)]

use std::sync::atomic::{AtomicU8, Ordering};

const LOCALE_EN: u8 = 0;
const LOCALE_ES: u8 = 1;

static LOCALE: AtomicU8 = AtomicU8::new(LOCALE_EN);

/// Locales supported by the built-in catalog.
pub const LOCALES: &[&str] = &["en", "es"];

/// Select the active locale. Returns an error message for unknown locales.
pub fn set_locale(code: &str) -> Result<(), String> {
    let normalized = code.trim().to_ascii_lowercase();
    let code = normalized.split(['_', '-']).next().unwrap_or("");
    let id = match code {
        "en" => LOCALE_EN,
        "es" => LOCALE_ES,
        other => return Err(unknown_locale(other)),
    };
    LOCALE.store(id, Ordering::Relaxed);
    Ok(())
}

/// The active locale code.
pub fn current_locale() -> &'static str {
    match LOCALE.load(Ordering::Relaxed) {
        LOCALE_ES => "es",
        _ => "en",
    }
}

fn es() -> bool {
    LOCALE.load(Ordering::Relaxed) == LOCALE_ES
}

pub mod keys {
    // CLI
    pub const CLI_USAGE: &str = "cli.usage";
    pub const CLI_OPT_O: &str = "cli.opt.o";
    pub const CLI_OPT_C: &str = "cli.opt.c";
    pub const CLI_OPT_SHARED: &str = "cli.opt.shared";
    pub const CLI_OPT_EMIT_C: &str = "cli.opt.emit_c";
    pub const CLI_OPT_HELP: &str = "cli.opt.help";
    pub const CLI_OPT_VERSION: &str = "cli.opt.version";
    pub const CLI_OPT_CC: &str = "cli.opt.cc";
    pub const CLI_OPT_INCLUDE: &str = "cli.opt.include";
    pub const CLI_OPT_LANG: &str = "cli.opt.lang";
    pub const CLI_OPT_DEBUG: &str = "cli.opt.debug";
    pub const CLI_UNKNOWN_OPTION: &str = "cli.unknown_option";
    pub const CLI_MISSING_ARG: &str = "cli.missing_arg";
    pub const CLI_MULTIPLE_INPUTS: &str = "cli.multiple_inputs";
    pub const CLI_NO_INPUT: &str = "cli.no_input";
    pub const CLI_FAILED_READ: &str = "cli.failed_read";
    pub const CLI_FAILED_WRITE: &str = "cli.failed_write";
    pub const CLI_FAILED_RUN_CC: &str = "cli.failed_run_cc";
    pub const CLI_WROTE: &str = "cli.wrote";
    pub const CLI_UNKNOWN_LOCALE: &str = "cli.unknown_locale";
    pub const CLI_NEW_USAGE: &str = "cli.new_usage";
    pub const CLI_CREATED_PROJECT: &str = "cli.created_project";
    pub const CLI_MANIFEST_MISSING: &str = "cli.manifest_missing";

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
    pub const CG_INCLUDE_CYCLE: &str = "codegen.include_cycle";
    pub const CG_MODULE_NAME_COLLISION: &str = "codegen.module_name_collision";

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
    pub const SEMA_INT_LITERAL_OUT_OF_RANGE: &str = "sema.int_literal_out_of_range";
    pub const SEMA_UNSIGNED_LITERAL_NEGATIVE: &str = "sema.unsigned_literal_negative";
    pub const SEMA_INDEX_TYPE: &str = "sema.index_type";
    pub const SEMA_INDEX_NOT_INDEXABLE: &str = "sema.index_not_indexable";
    pub const SEMA_UNREACHABLE_CODE: &str = "sema.unreachable_code";
    pub const SEMA_UNUSED_PARAMETER: &str = "sema.unused_parameter";
    pub const SEMA_SHADOWED_GLOBAL: &str = "sema.shadowed_global";
    pub const SEMA_RAW_PRINTF_DEPRECATED: &str = "sema.raw_printf_deprecated";
    pub const SEMA_RAW_PRINTF_DEPRECATED_NOTE: &str = "sema.raw_printf_deprecated_note";
    pub const SEMA_UNVAR_GLOBAL: &str = "sema.unvar_global";
    pub const SEMA_UNVAR_HANDLE: &str = "sema.unvar_handle";
    pub const SEMA_UNVAR_HAS_HANDLES: &str = "sema.unvar_has_handles";
    pub const SEMA_UNVAR_TYPE_MISMATCH: &str = "sema.unvar_type_mismatch";
    pub const SEMA_USE_AFTER_UNVAR: &str = "sema.use_after_unvar";
    pub const SEMA_ALREADY_UNVARRED: &str = "sema.already_unvarred";
    pub const SEMA_ARRAY_ELEMENT_MIXED: &str = "sema.array_element_mixed";
    pub const SEMA_DESTROY_NOT_ALL_PATHS: &str = "sema.destroy_not_all_paths";
    pub const SEMA_PTR_REF_REDIRECT: &str = "sema.ptr_ref_redirect";
    pub const SEMA_MODULE_UNKNOWN_MEMBER: &str = "sema.module_unknown_member";
}

// ---------------------------------------------------------------------------
// Catalog helpers
// ---------------------------------------------------------------------------

fn unknown_locale(code: &str) -> String {
    if es() {
        format!(
            "Idioma desconocido '{}'. Idiomas disponibles: {}",
            code,
            LOCALES.join(", ")
        )
    } else {
        format!(
            "Unknown locale '{}'. Available locales: {}",
            code,
            LOCALES.join(", ")
        )
    }
}

// --- CLI ---

pub fn cli_usage() -> &'static str {
    if es() {
        "Uso: cyz <archivo.cyz> [opciones]"
    } else {
        "Usage: cyz <file.cyz> [options]"
    }
}

pub fn cli_opt_o() -> &'static str {
    if es() {
        "  -o <archivo>   Archivo de salida (por defecto: a.out, o <entrada>.o con -c, o <entrada>.so con -shared)"
    } else {
        "  -o <file>      Output file (default: a.out, or <input>.o with -c, or <input>.so with -shared)"
    }
}

pub fn cli_opt_c() -> &'static str {
    if es() {
        "  -c             Solo compilar, generar objeto (.o)"
    } else {
        "  -c             Compile only, produce object file (.o)"
    }
}

pub fn cli_opt_shared() -> &'static str {
    if es() {
        "  -shared        Generar biblioteca compartida (.so)"
    } else {
        "  -shared        Produce shared library (.so)"
    }
}

pub fn cli_opt_emit_c() -> &'static str {
    if es() {
        "  --emit-c       Generar el C generado y detenerse"
    } else {
        "  --emit-c       Emit generated C source and stop"
    }
}

pub fn cli_opt_help() -> &'static str {
    if es() {
        "  -h, --help     Mostrar esta ayuda"
    } else {
        "  -h, --help     Show this help"
    }
}

pub fn cli_opt_version() -> &'static str {
    if es() {
        "  -V, --version  Mostrar la versión del compilador"
    } else {
        "  -V, --version  Show compiler version"
    }
}

pub fn cli_opt_cc() -> &'static str {
    if es() {
        "  --cc <prog>    Compilador de C a usar (por defecto: $CYZ_CC o cc)"
    } else {
        "  --cc <prog>    C compiler to use (default: $CYZ_CC or cc)"
    }
}

pub fn cli_opt_include() -> &'static str {
    if es() {
        "  -I <dir>       Añadir directorio de búsqueda de includes (repetible)"
    } else {
        "  -I <dir>       Add an include search directory (repeatable)"
    }
}

pub fn cli_opt_lang() -> &'static str {
    if es() {
        "  --lang <code>  Idioma de los mensajes (en, es; por defecto: $CYZ_LANG o en)"
    } else {
        "  --lang <code>  Message locale (en, es; default: $CYZ_LANG or en)"
    }
}

pub fn cli_opt_debug() -> &'static str {
    if es() {
        "  --debug        Emitir directivas #line para mapear el C a .cyz"
    } else {
        "  --debug        Emit #line directives mapping C back to .cyz"
    }
}

pub fn cli_unknown_option(opt: &str) -> String {
    if es() {
        format!("Opción desconocida: {}", opt)
    } else {
        format!("Unknown option: {}", opt)
    }
}

pub fn cli_opt_warn() -> &'static str {
    if es() {
        "  -Werror        Tratar las advertencias como errores\n  --warn <nivel> allow | warn | error (por defecto: warn)"
    } else {
        "  -Werror        Treat warnings as errors\n  --warn <level> allow | warn | error (default: warn)"
    }
}

pub fn cli_unknown_warn_level(level: &str) -> String {
    if es() {
        format!("Nivel de advertencia desconocido: {} (use allow, warn o error)", level)
    } else {
        format!("Unknown warning level: {} (use allow, warn, or error)", level)
    }
}

pub fn cli_missing_arg(opt: &str) -> String {
    if es() {
        format!("Falta un argumento para la opción {}", opt)
    } else {
        format!("Missing argument for option {}", opt)
    }
}

pub fn cli_multiple_inputs(first: &str, extra: &str) -> String {
    if es() {
        format!("Se esperaba un solo archivo de entrada, pero se encontraron '{}' y '{}'", first, extra)
    } else {
        format!("Expected a single input file, but found '{}' and '{}'", first, extra)
    }
}

pub fn cli_no_input() -> &'static str {
    if es() {
        "No se especificó ningún archivo de entrada"
    } else {
        "No input file specified"
    }
}

pub fn cli_failed_read(path: &str, err: impl std::fmt::Display) -> String {
    if es() {
        format!("No se pudo leer '{}': {}", path, err)
    } else {
        format!("Failed to read '{}': {}", path, err)
    }
}

pub fn cli_failed_write(path: &str, err: impl std::fmt::Display) -> String {
    if es() {
        format!("No se pudo escribir '{}': {}", path, err)
    } else {
        format!("Failed to write '{}': {}", path, err)
    }
}

pub fn cli_failed_run_cc(err: impl std::fmt::Display) -> String {
    if es() {
        format!("No se pudo ejecutar el compilador de C: {}", err)
    } else {
        format!("Failed to run C compiler: {}", err)
    }
}

pub fn cli_wrote(path: &str) -> String {
    if es() {
        format!("Escrito {}", path)
    } else {
        format!("Wrote {}", path)
    }
}

pub fn cli_unknown_locale(code: &str) -> String {
    unknown_locale(code)
}

pub fn cli_new_usage() -> &'static str {
    if es() {
        "Uso: cyz new <nombre-del-proyecto>"
    } else {
        "Usage: cyz new <project-name>"
    }
}

pub fn cli_created_project(path: &str) -> String {
    if es() {
        format!("Proyecto creado en {}", path)
    } else {
        format!("Created project at {}", path)
    }
}

pub fn cli_manifest_missing(path: &str) -> String {
    if es() {
        format!("No se encontró el manifiesto del proyecto: {}", path)
    } else {
        format!("Project manifest not found: {}", path)
    }
}

// --- Diagnostics ---

pub fn diag_error() -> &'static str {
    if es() { "error" } else { "error" }
}

pub fn diag_note() -> &'static str {
    if es() { "nota" } else { "note" }
}

pub fn diag_warning() -> &'static str {
    if es() { "aviso" } else { "warning" }
}

// --- Lexer ---

pub fn lex_unterminated_block_comment() -> &'static str {
    if es() {
        "Comentario de bloque sin cerrar"
    } else {
        "Unterminated block comment"
    }
}

pub fn lex_unterminated_string() -> &'static str {
    if es() {
        "Cadena de texto sin cerrar"
    } else {
        "Unterminated string literal"
    }
}

pub fn lex_unterminated_char() -> &'static str {
    if es() {
        "Literal de carácter sin cerrar"
    } else {
        "Unterminated char literal"
    }
}

pub fn lex_unexpected_char(ch: char) -> String {
    if es() {
        format!("Carácter inesperado '{}'", ch)
    } else {
        format!("Unexpected character '{}'", ch)
    }
}

// --- Parser ---

pub fn parse_expected(expected: &str, got: &str) -> String {
    if es() {
        format!("Se esperaba {}, se obtuvo {}", expected, got)
    } else {
        format!("Expected {}, got {}", expected, got)
    }
}

pub fn parse_expected_ident(got: &str) -> String {
    if es() {
        format!("Se esperaba un identificador, se obtuvo {}", got)
    } else {
        format!("Expected identifier, got {}", got)
    }
}

pub fn parse_unexpected_in_include(got: &str) -> String {
    if es() {
        format!("Inesperado en include: {}", got)
    } else {
        format!("Unexpected in include: {}", got)
    }
}

pub fn parse_expected_type(got: &str) -> String {
    if es() {
        format!("Se esperaba un tipo, se obtuvo {}", got)
    } else {
        format!("Expected type, got {}", got)
    }
}

pub fn parse_unexpected_token_expr(got: &str) -> String {
    if es() {
        format!("Token inesperado en expresión: {}", got)
    } else {
        format!("Unexpected token in expression: {}", got)
    }
}

pub fn parse_bad_int(s: &str) -> String {
    if es() {
        format!("entero inválido {}", s)
    } else {
        format!("bad int {}", s)
    }
}

pub fn parse_bad_float(s: &str) -> String {
    if es() {
        format!("flotante inválido {}", s)
    } else {
        format!("bad float {}", s)
    }
}

pub fn codegen_unknown_dyn_method(name: &str) -> String {
    if es() {
        format!("Método dinámico desconocido '{}'", name)
    } else {
        format!("Unknown dynamic method '{}'", name)
    }
}

pub fn sema_await_task(got: &str) -> String {
    if es() {
        format!("'await' requiere una tarea, se obtuvo {}", got)
    } else {
        format!("'await' requires a task, got {}", got)
    }
}

pub fn parse_unknown_macro(name: &str) -> String {
    if es() {
        format!("Macro desconocida '{}'", name)
    } else {
        format!("Unknown macro '{}'", name)
    }
}

pub fn parse_macro_arity(name: &str, expected: usize, got: usize) -> String {
    if es() {
        format!("La macro '{}' esperaba {} argumento(s), se dieron {}", name, expected, got)
    } else {
        format!("Macro '{}' expects {} argument(s), got {}", name, expected, got)
    }
}

pub fn parse_macro_not_expr(name: &str) -> String {
    if es() {
        format!("La macro '{}' no produce una expresión", name)
    } else {
        format!("Macro '{}' does not produce an expression", name)
    }
}

// --- Codegen/includes ---

pub fn codegen_could_not_find_include(name: &str) -> String {
    if es() {
        format!("No se encontró el archivo incluido: {}", name)
    } else {
        format!("Could not find included file: {}", name)
    }
}

pub fn codegen_failed_read(name: &str, err: impl std::fmt::Display) -> String {
    if es() {
        format!("No se pudo leer {}: {}", name, err)
    } else {
        format!("Failed to read {}: {}", name, err)
    }
}

pub fn codegen_include_cycle(chain: &str) -> String {
    if es() {
        format!("Ciclo de includes detectado: {}", chain)
    } else {
        format!("Include cycle detected: {}", chain)
    }
}

pub fn codegen_module_name_collision(a: &str, b: &str) -> String {
    if es() {
        format!("Colisión de nombres entre módulos: '{}' y '{}'", a, b)
    } else {
        format!("Module name collision between '{}' and '{}'", a, b)
    }
}

// --- Semantic ---

pub fn sema_duplicate_global(name: &str) -> String {
    if es() {
        format!("Declaración global duplicada '{}'", name)
    } else {
        format!("Duplicate global declaration '{}'", name)
    }
}

pub fn sema_duplicate_scope(name: &str) -> String {
    if es() {
        format!("Declaración duplicada '{}' en el mismo ámbito", name)
    } else {
        format!("Duplicate declaration '{}' in the same scope", name)
    }
}

pub fn sema_duplicate_decl(name: &str) -> String {
    if es() {
        format!("Declaración duplicada '{}'", name)
    } else {
        format!("Duplicate declaration '{}'", name)
    }
}

pub fn sema_must_destroy(kind: &str, name: &str) -> String {
    if es() {
        format!("{} '{}' debe destruirse explícitamente antes de salir del ámbito", kind, name)
    } else {
        format!("{} '{}' must be explicitly destroyed before leaving scope", kind, name)
    }
}

pub fn sema_declared_here(filename: &str, line: usize, col: usize) -> String {
    if es() {
        format!("Declarado aquí: {}:{}:{}", filename, line, col)
    } else {
        format!("Declared here: {}:{}:{}", filename, line, col)
    }
}

pub fn sema_type_mismatch(ctx: &str, expected: &str, got: &str) -> String {
    if es() {
        format!("Tipo incompatible en {}: se esperaba {}, se obtuvo {}", ctx, expected, got)
    } else {
        format!("Type mismatch in {}: expected {}, got {}", ctx, expected, got)
    }
}

pub fn sema_no_implicit_conversions() -> &'static str {
    if es() {
        "Cyz requiere tipos estáticos exactos sin conversiones implícitas"
    } else {
        "Cyz requires exact static types with no implicit conversions"
    }
}

pub fn sema_missing_return(expected: &str) -> String {
    if es() {
        format!("Falta el valor de retorno, se esperaba {}", expected)
    } else {
        format!("Missing return value, expected {}", expected)
    }
}

pub fn sema_return_outside_function() -> &'static str {
    if es() {
        "Sentencia return fuera de una función"
    } else {
        "Return statement outside of function"
    }
}

pub fn sema_invalid_ptr_ref_target_type(name: &str, target_ty: &str, declared_ty: &str) -> String {
    if es() {
        format!("Tipo de destino de puntero/referencia incompatible: el destino '{}' tiene tipo {}, pero se especificó {}", name, target_ty, declared_ty)
    } else {
        format!("Pointer/reference target type mismatch: target '{}' has type {}, but {} was specified", name, target_ty, declared_ty)
    }
}

pub fn sema_invalid_ptr_ref_target(name: &str) -> String {
    if es() {
        format!("Destino de puntero/referencia inválido '{}'", name)
    } else {
        format!("Invalid pointer/reference target '{}'", name)
    }
}

pub fn sema_invalid_ptr_ref_target_note() -> &'static str {
    if es() {
        "El destino debe ser una variable accesible en el ámbito y del mismo ámbito"
    } else {
        "Target must be an accessible variable in scope"
    }
}

pub fn sema_invalid_ptr_ref_target_expect_ident() -> &'static str {
    if es() {
        "Destino de puntero/referencia inválido: se esperaba un identificador de variable"
    } else {
        "Invalid pointer/reference target: expected a variable identifier"
    }
}

pub fn sema_cannot_destroy_outside_scope(kind: &str, name: &str) -> String {
    if es() {
        format!("No se puede destruir {} '{}' fuera de un ámbito", kind, name)
    } else {
        format!("Cannot destroy {} '{}' outside of a scope", kind, name)
    }
}

pub fn sema_cannot_destroy_not_found(kind: &str, name: &str) -> String {
    if es() {
        format!("No se puede destruir {} '{}': no se encontró en el ámbito actual o no es accesible", kind, name)
    } else {
        format!("Cannot destroy {} '{}': not found in current scope or not accessible", kind, name)
    }
}

pub fn sema_unptr_type_mismatch(name: &str, actual: &str, specified: &str) -> String {
    if es() {
        format!("Tipo incompatible en unptr para '{}': el puntero tiene tipo {}, unptr especifica {}", name, actual, specified)
    } else {
        format!("unptr type mismatch for '{}': pointer has type {}, unptr specifies {}", name, actual, specified)
    }
}

pub fn sema_unptr_target_mismatch(name: &str, expected: &str, got: &str) -> String {
    if es() {
        format!("Destino incompatible en unptr para '{}': se esperaba '{}', se obtuvo '{}'", name, expected, got)
    } else {
        format!("unptr target mismatch for '{}': expected target '{}', got '{}'", name, expected, got)
    }
}

pub fn sema_unptr_target_expect_ident() -> &'static str {
    if es() {
        "El destino de unptr debe ser el identificador de variable original"
    } else {
        "unptr target must be the original variable identifier"
    }
}

pub fn sema_ptr_already_destroyed(name: &str) -> String {
    if es() {
        format!("El puntero '{}' ya fue destruido", name)
    } else {
        format!("Pointer '{}' is already destroyed", name)
    }
}

pub fn sema_unref_type_mismatch(name: &str, actual: &str, specified: &str) -> String {
    if es() {
        format!("Tipo incompatible en unref para '{}': la referencia tiene tipo {}, unref especifica {}", name, actual, specified)
    } else {
        format!("unref type mismatch for '{}': reference has type {}, unref specifies {}", name, actual, specified)
    }
}

pub fn sema_unref_target_mismatch(name: &str, expected: &str, got: &str) -> String {
    if es() {
        format!("Destino incompatible en unref para '{}': se esperaba '{}', se obtuvo '{}'", name, expected, got)
    } else {
        format!("unref target mismatch for '{}': expected target '{}', got '{}'", name, expected, got)
    }
}

pub fn sema_unref_target_expect_ident() -> &'static str {
    if es() {
        "El destino de unref debe ser el identificador de variable original"
    } else {
        "unref target must be the original variable identifier"
    }
}

pub fn sema_ref_already_destroyed(name: &str) -> String {
    if es() {
        format!("La referencia '{}' ya fue destruida", name)
    } else {
        format!("Reference '{}' is already destroyed", name)
    }
}

pub fn sema_wrong_destroy_use_unptr(name: &str) -> String {
    if es() {
        format!("'{}' es un puntero; use unptr para destruirlo", name)
    } else {
        format!("'{}' is a pointer; use unptr to destroy it", name)
    }
}

pub fn sema_wrong_destroy_use_unref(name: &str) -> String {
    if es() {
        format!("'{}' es una referencia; use unref para destruirla", name)
    } else {
        format!("'{}' is a reference; use unref to destroy it", name)
    }
}

pub fn sema_not_a_pointer_or_ref(name: &str, kind: &str) -> String {
    if es() {
        format!("'{}' no es un {}", name, kind)
    } else {
        format!("'{}' is not a {}", name, kind)
    }
}

pub fn sema_var_not_accessible_nested(name: &str) -> String {
    if es() {
        format!("La variable '{}' no es accesible desde ámbitos anidados", name)
    } else {
        format!("Variable '{}' is not accessible from nested scopes", name)
    }
}

pub fn sema_var_not_accessible_nested_note() -> &'static str {
    if es() {
        "En Cyz, las variables ordinarias declaradas en un ámbito externo no pueden accederse desde ámbitos internos/anidados; use 'global' para visibilidad global"
    } else {
        "In Cyz, ordinary variables declared in an outer scope cannot be accessed from inner/nested scopes; use 'global' for global visibility"
    }
}

pub fn sema_undefined_var(name: &str) -> String {
    if es() {
        format!("Variable no definida '{}'", name)
    } else {
        format!("Undefined variable '{}'", name)
    }
}

pub fn sema_used_before_assignment(name: &str) -> String {
    if es() {
        format!("La variable '{}' puede usarse antes de asignarse", name)
    } else {
        format!("Variable '{}' may be used before assignment", name)
    }
}

pub fn sema_invalid_cast(from: &str, to: &str) -> String {
    if es() {
        format!("Conversión inválida de {} a {}", from, to)
    } else {
        format!("Invalid cast from {} to {}", from, to)
    }
}

pub fn sema_cannot_assign_const(name: &str) -> String {
    if es() {
        format!("No se puede asignar a la variable constante '{}'", name)
    } else {
        format!("Cannot assign to const variable '{}'", name)
    }
}

pub fn sema_invalid_assign_target() -> &'static str {
    if es() {
        "Destino de asignación inválido"
    } else {
        "Invalid assignment target"
    }
}

pub fn sema_arith_type_mismatch(lt: &str, rt: &str) -> String {
    if es() {
        format!("Los operandos aritméticos deben tener el mismo tipo numérico, se obtuvo {} y {}", lt, rt)
    } else {
        format!("Arithmetic operands must have the same numeric type, got {} and {}", lt, rt)
    }
}

pub fn sema_cmp_type_mismatch(lt: &str, rt: &str) -> String {
    if es() {
        format!("Los operandos de comparación deben tener el mismo tipo, se obtuvo {} y {}", lt, rt)
    } else {
        format!("Comparison operands must have the same type, got {} and {}", lt, rt)
    }
}

pub fn sema_logical_bool_required() -> &'static str {
    if es() {
        "Los operadores lógicos requieren operandos bool"
    } else {
        "Logical operators require bool operands"
    }
}

pub fn sema_neg_numeric_required() -> &'static str {
    if es() {
        "La negación requiere un operando numérico"
    } else {
        "Negation requires a numeric operand"
    }
}

pub fn sema_not_bool_required() -> &'static str {
    if es() {
        "La negación lógica requiere un operando bool"
    } else {
        "Logical not requires a bool operand"
    }
}

pub fn sema_func_arity(name: &str, expected: usize, got: usize) -> String {
    if es() {
        format!("La función '{}' espera {} argumentos, se obtuvieron {}", name, expected, got)
    } else {
        format!("Function '{}' expects {} arguments, got {}", name, expected, got)
    }
}

pub fn sema_ptr_ref_same_scope(kind: &str, name: &str, target: &str) -> String {
    if es() {
        format!("{} '{}' debe existir en el mismo ámbito exacto que su destino '{}'", kind, name, target)
    } else {
        format!("{} '{}' must exist in the exact same scope as its target '{}'", kind, name, target)
    }
}

pub fn sema_ptr_ref_not_meaningfully_used(kind: &str, name: &str) -> String {
    if es() {
        format!("{} '{}' debe usarse de forma significativa", kind, name)
    } else {
        format!("{} '{}' must be meaningfully used", kind, name)
    }
}

pub fn sema_int_literal_out_of_range(lit: &str, ty: &str) -> String {
    if es() {
        format!("El literal entero {} no cabe en el tipo {}", lit, ty)
    } else {
        format!("Integer literal {} does not fit in type {}", lit, ty)
    }
}

pub fn sema_unsigned_literal_negative(lit: &str, ty: &str) -> String {
    if es() {
        format!("El literal {} no puede ser negativo para el tipo sin signo {}", lit, ty)
    } else {
        format!("Literal {} cannot be negative for unsigned type {}", lit, ty)
    }
}

pub fn sema_index_type(found: &str) -> String {
    if es() {
        format!("El índice debe ser un entero, se obtuvo {}", found)
    } else {
        format!("Index must be an integer, got {}", found)
    }
}

pub fn sema_index_not_indexable(found: &str) -> String {
    if es() {
        format!("El tipo {} no se puede indexar", found)
    } else {
        format!("Type {} cannot be indexed", found)
    }
}

pub fn sema_unreachable_code() -> &'static str {
    if es() {
        "Código inalcanzable"
    } else {
        "Unreachable code"
    }
}

pub fn sema_unused_parameter(name: &str) -> String {
    if es() {
        format!("Parámetro no usado '{}'", name)
    } else {
        format!("Unused parameter '{}'", name)
    }
}

pub fn sema_shadowed_global(name: &str) -> String {
    if es() {
        format!("La declaración local '{}' oculta una variable global", name)
    } else {
        format!("Local declaration '{}' shadows a global", name)
    }
}

pub fn sema_raw_printf_deprecated() -> &'static str {
    if es() {
        "io.printf con una cadena de formato C está obsoleto"
    } else {
        "io.printf with a C format string is deprecated"
    }
}

pub fn sema_raw_printf_deprecated_note() -> &'static str {
    if es() {
        "Use cadenas interpoladas con marcadores {} en su lugar"
    } else {
        "Use interpolated strings with {} placeholders instead"
    }
}

pub fn sema_array_element_mixed(expected: &str, got: &str) -> String {
    if es() {
        format!("Elemento de array incompatible: se esperaba {}, se obtuvo {}", expected, got)
    } else {
        format!("Array element type mismatch: expected {}, got {}", expected, got)
    }
}

pub fn sema_destroy_not_all_paths(kind: &str, name: &str) -> String {
    if es() {
        format!("{} '{}' debe destruirse explícitamente en todos los caminos de control antes de salir del ámbito", kind, name)
    } else {
        format!("{} '{}' must be explicitly destroyed on all control-flow paths before leaving scope", kind, name)
    }
}

pub fn sema_ptr_ref_redirect(name: &str) -> String {
    if es() {
        format!("No se puede redirigir '{}' a otro destino; destruya y cree uno nuevo", name)
    } else {
        format!("Cannot redirect '{}' to another target; destroy it and create a new one", name)
    }
}

pub fn sema_module_unknown_member(module: &str, member: &str) -> String {
    if es() {
        format!("Miembro desconocido '{}' en el módulo '{}'", member, module)
    } else {
        format!("Unknown member '{}' in module '{}'", member, module)
    }
}

pub fn sema_member_unknown(field: &str) -> String {
    if es() {
        format!("Miembro no compatible '{}'", field)
    } else {
        format!("Unsupported member '{}'", field)
    }
}

pub fn sema_undefined_function(name: &str) -> String {
    if es() {
        format!("Función no definida '{}'", name)
    } else {
        format!("Undefined function '{}'", name)
    }
}

pub fn sema_unreachable_code_note() -> &'static str {
    if es() {
        "Este código nunca se ejecutará; se omite el análisis posterior"
    } else {
        "This code will never execute; further analysis of it is skipped"
    }
}

// --- CLI extras ---

pub fn cli_about(version: &str) -> String {
    if es() {
        format!("Compilador Cyz {}", version)
    } else {
        format!("Cyz compiler {}", version)
    }
}

pub fn cli_version(version: &str) -> String {
    if es() {
        format!("cyz {}", version)
    } else {
        format!("cyz {}", version)
    }
}

pub fn cli_conflicting_flags(a: &str, b: &str) -> String {
    if es() {
        format!("Las opciones {} y {} no se pueden usar juntas", a, b)
    } else {
        format!("Options {} and {} cannot be used together", a, b)
    }
}

pub fn cli_note_run_help() -> &'static str {
    if es() {
        "Use 'cyz --help' para más información"
    } else {
        "Run 'cyz --help' for more information"
    }
}

// --- Runtime ---

/// Message emitted by generated C code when an array index is out of bounds.
pub fn runtime_bounds_error() -> &'static str {
    if es() {
        "Índice de array fuera de rango"
    } else {
        "Array index out of bounds"
    }
}

pub fn runtime_slice_error() -> &'static str {
    if es() {
        "Rango de slice inválido"
    } else {
        "Invalid slice range"
    }
}

// --- Extended language diagnostics ---

pub fn sema_unused_variable(name: &str) -> String {
    if es() {
        format!("Variable no usada '{}'", name)
    } else {
        format!("Unused variable '{}'", name)
    }
}

pub fn sema_unknown_type(name: &str) -> String {
    if es() {
        format!("Tipo desconocido '{}'", name)
    } else {
        format!("Unknown type '{}'", name)
    }
}

pub fn sema_generic_arity(name: &str, expected: usize, got: usize) -> String {
    if es() {
        format!("'{}' espera {} argumentos de tipo, se obtuvieron {}", name, expected, got)
    } else {
        format!("'{}' expects {} type arguments, got {}", name, expected, got)
    }
}

pub fn sema_void_not_allowed() -> &'static str {
    if es() { "El tipo void no puede usarse aquí" } else { "Type void cannot be used here" }
}

pub fn sema_duplicate_generic_param(name: &str) -> String {
    if es() {
        format!("Parámetro de tipo duplicado '{}'", name)
    } else {
        format!("Duplicate generic parameter '{}'", name)
    }
}

pub fn sema_duplicate_field(name: &str) -> String {
    if es() {
        format!("Campo duplicado '{}'", name)
    } else {
        format!("Duplicate field '{}'", name)
    }
}

pub fn sema_unknown_field(ty: &str, field: &str) -> String {
    if es() {
        format!("Campo desconocido '{}' en el tipo '{}'", field, ty)
    } else {
        format!("Unknown field '{}' on type '{}'", field, ty)
    }
}

pub fn sema_missing_field(ty: &str, field: &str) -> String {
    if es() {
        format!("Falta el campo '{}' en el literal de '{}'", field, ty)
    } else {
        format!("Missing field '{}' in '{}' literal", field, ty)
    }
}

pub fn sema_duplicate_variant(name: &str) -> String {
    if es() {
        format!("Variante duplicada '{}'", name)
    } else {
        format!("Duplicate variant '{}'", name)
    }
}

pub fn sema_unknown_variant(enum_name: &str, variant: &str) -> String {
    if es() {
        format!("Variante desconocida '{}' en '{}'", variant, enum_name)
    } else {
        format!("Unknown variant '{}' in '{}'", variant, enum_name)
    }
}

pub fn sema_duplicate_method(name: &str) -> String {
    if es() {
        format!("Método duplicado '{}'", name)
    } else {
        format!("Duplicate method '{}'", name)
    }
}

pub fn sema_impl_missing_method(trait_name: &str, method: &str) -> String {
    if es() {
        format!("La implementación de '{}' no define el método '{}'", trait_name, method)
    } else {
        format!("Implementation of '{}' is missing method '{}'", trait_name, method)
    }
}

pub fn sema_impl_method_mismatch(trait_name: &str, method: &str) -> String {
    if es() {
        format!("La firma del método '{}' no coincide con el trait '{}'", method, trait_name)
    } else {
        format!("Signature of method '{}' does not match trait '{}'", method, trait_name)
    }
}

pub fn sema_unknown_trait(name: &str) -> String {
    if es() {
        format!("Trait desconocido '{}'", name)
    } else {
        format!("Unknown trait '{}'", name)
    }
}

pub fn sema_duplicate_literal(suffix: &str) -> String {
    if es() {
        format!("Sufijo de literal duplicado '{}'", suffix)
    } else {
        format!("Duplicate literal suffix '{}'", suffix)
    }
}

pub fn sema_bad_literal_function(name: &str) -> String {
    if es() {
        format!("La función de literal '{}' debe aceptar exactamente un argumento numérico", name)
    } else {
        format!("Literal function '{}' must take exactly one numeric argument", name)
    }
}

pub fn sema_unknown_literal(suffix: &str) -> String {
    if es() {
        format!("Sufijo de literal desconocido '{}'", suffix)
    } else {
        format!("Unknown literal suffix '{}'", suffix)
    }
}

pub fn sema_function_no_return(name: &str, ret: &str) -> String {
    if es() {
        format!("La función '{}' puede terminar sin devolver un valor de tipo {}", name, ret)
    } else {
        format!("Function '{}' can fall off the end without returning {}", name, ret)
    }
}

pub fn sema_void_return_value() -> &'static str {
    if es() {
        "Una función void no puede devolver un valor"
    } else {
        "A void function cannot return a value"
    }
}

pub fn sema_switch_type(ty: &str) -> String {
    if es() {
        format!("La expresión de switch debe ser entera, char, bool o enum, se obtuvo {}", ty)
    } else {
        format!("Switch expression must be integer, char, bool, or enum, got {}", ty)
    }
}

pub fn sema_duplicate_case(value: &str) -> String {
    if es() {
        format!("Etiqueta case duplicada {}", value)
    } else {
        format!("Duplicate case label {}", value)
    }
}

pub fn sema_case_not_constant() -> &'static str {
    if es() {
        "La etiqueta case debe ser una constante entera"
    } else {
        "Case label must be an integer constant"
    }
}

pub fn sema_duplicate_default() -> &'static str {
    if es() {
        "Etiqueta default duplicada"
    } else {
        "Duplicate default label"
    }
}

pub fn sema_break_outside_loop() -> &'static str {
    if es() {
        "break solo puede usarse dentro de un bucle o switch"
    } else {
        "break may only be used inside a loop or switch"
    }
}

pub fn sema_continue_outside_loop() -> &'static str {
    if es() {
        "continue solo puede usarse dentro de un bucle"
    } else {
        "continue may only be used inside a loop"
    }
}

pub fn sema_throw_string(ty: &str) -> String {
    if es() {
        format!("throw requiere un valor string, se obtuvo {}", ty)
    } else {
        format!("throw requires a string value, got {}", ty)
    }
}

pub fn sema_match_not_exhaustive(ty: &str) -> String {
    if es() {
        format!("La expresión match sobre {} no es exhaustiva; añada un patrón _", ty)
    } else {
        format!("Match on {} is not exhaustive; add a wildcard pattern", ty)
    }
}

pub fn sema_duplicate_binding(name: &str) -> String {
    if es() {
        format!("Variable de patrón duplicada '{}'", name)
    } else {
        format!("Duplicate pattern binding '{}'", name)
    }
}

pub fn sema_pattern_type(got: &str, expected: &str) -> String {
    if es() {
        format!("Patrón de tipo {}, se esperaba {}", got, expected)
    } else {
        format!("Pattern has type {}, expected {}", got, expected)
    }
}

pub fn sema_pattern_enum_mismatch(enum_name: &str, got: &str) -> String {
    if es() {
        format!("El patrón usa el enum '{}' pero el valor es de tipo {}", enum_name, got)
    } else {
        format!("Pattern uses enum '{}' but value has type {}", enum_name, got)
    }
}

pub fn sema_pattern_struct_mismatch(pattern: &str, got: &str) -> String {
    if es() {
        format!("El patrón de struct '{}' no coincide con el tipo {}", pattern, got)
    } else {
        format!("Struct pattern '{}' does not match type {}", pattern, got)
    }
}

pub fn sema_or_pattern_binding() -> &'static str {
    if es() {
        "Los patrones alternativos no pueden contener enlaces"
    } else {
        "Or-patterns cannot contain bindings"
    }
}

pub fn sema_empty_array_no_type() -> &'static str {
    if es() {
        "No se puede inferir el tipo de un array vacío; use un contexto tipado"
    } else {
        "Cannot infer the type of an empty array; use a typed context"
    }
}

pub fn sema_method_needs_call(method: &str) -> String {
    if es() {
        format!("El método '{}' debe llamarse con argumentos", method)
    } else {
        format!("Method '{}' must be called", method)
    }
}

pub fn sema_static_member(field: &str, ty: &str) -> String {
    if es() {
        format!("El miembro estático '{}' de '{}' no es compatible", field, ty)
    } else {
        format!("Static member '{}' of '{}' is not supported", field, ty)
    }
}

pub fn sema_operator_arity(method: &str) -> String {
    if es() {
        format!("El operador '{method}' debe tener exactamente un parámetro")
    } else {
        format!("Operator method '{}' must take exactly one parameter", method)
    }
}

pub fn sema_operator_not_defined(op: &str, ty: &str) -> String {
    if es() {
        format!("El operador {} no está definido para el tipo {}", op, ty)
    } else {
        format!("Operator {} is not defined for type {}", op, ty)
    }
}

pub fn sema_unknown_method(ty: &str, method: &str) -> String {
    if es() {
        format!("Método desconocido '{}' en el tipo '{}'", method, ty)
    } else {
        format!("Unknown method '{}' on type '{}'", method, ty)
    }
}

pub fn sema_not_callable(name: &str) -> String {
    if es() {
        format!("'{}' no es invocable", name)
    } else {
        format!("'{}' is not callable", name)
    }
}

pub fn sema_generic_type_args_required(name: &str) -> String {
    if es() {
        format!("La función genérica '{}' requiere argumentos de tipo explícitos, por ejemplo {0}[int32](...)", name)
    } else {
        format!("Generic function '{}' requires explicit type arguments, e.g. {0}[int32](...)", name)
    }
}

pub fn sema_not_generic(name: &str) -> String {
    if es() {
        format!("La función '{}' no es genérica", name)
    } else {
        format!("Function '{}' is not generic", name)
    }
}

pub fn sema_method_requires_lvalue(method: &str) -> String {
    if es() {
        format!("El método '{}' requiere una variable o campo modificable", method)
    } else {
        format!("Method '{}' requires a mutable variable or field", method)
    }
}

pub fn sema_printf_missing_args(needed: usize, got: usize) -> String {
    if es() {
        format!("io.printf necesita {} argumentos posicionales, se obtuvieron {}", needed, got)
    } else {
        format!("io.printf needs {} positional arguments, got {}", needed, got)
    }
}

pub fn sema_printf_extra_args(needed: usize, got: usize) -> String {
    if es() {
        format!("io.printf recibió {} argumentos posicionales pero el formato usa {}", got, needed)
    } else {
        format!("io.printf received {} positional arguments but the format uses {}", got, needed)
    }
}

pub fn sema_printf_raw_args() -> &'static str {
    if es() {
        "io.printf con argumentos extra requiere marcadores {} en la cadena de formato"
    } else {
        "io.printf with extra arguments requires {} placeholders in the format string"
    }
}

pub fn sema_printf_format_type() -> &'static str {
    if es() {
        "El primer argumento de io.printf debe ser una cadena"
    } else {
        "The first argument of io.printf must be a string"
    }
}

pub fn sema_not_struct(ty: &str) -> String {
    if es() {
        format!("El tipo '{}' no es un struct o union", ty)
    } else {
        format!("Type '{}' is not a struct or union", ty)
    }
}

pub fn sema_union_one_field() -> &'static str {
    if es() {
        "Un literal de union debe inicializar exactamente un campo"
    } else {
        "A union literal must initialize exactly one field"
    }
}

pub fn sema_ternary_type(a: &str, b: &str) -> String {
    if es() {
        format!("Las ramas del operador ternario tienen tipos incompatibles: {} y {}", a, b)
    } else {
        format!("Ternary branches have incompatible types: {} and {}", a, b)
    }
}




// --- Manifest / project commands ---

pub fn cli_opt_build() -> &'static str {
    if es() {
        "  build [--release]        Compila el proyecto descrito por cyz.toml"
    } else {
        "  build [--release]        Build the project described by cyz.toml"
    }
}

pub fn cli_opt_run() -> &'static str {
    if es() {
        "  run [--release]          Compila y ejecuta el proyecto"
    } else {
        "  run [--release]          Build and run the project"
    }
}

pub fn cli_opt_check() -> &'static str {
    if es() {
        "  check                    Analiza el proyecto sin generar binario"
    } else {
        "  check                    Analyze the project without producing a binary"
    }
}

pub fn cli_manifest_bad(line: &str) -> String {
    if es() {
        format!("Entrada de cyz.toml inválida: '{}'", line)
    } else {
        format!("Invalid cyz.toml entry: '{}'", line)
    }
}

pub fn cli_manifest_no_entry() -> &'static str {
    if es() {
        "cyz.toml no define el campo 'entry'"
    } else {
        "cyz.toml does not define the 'entry' field"
    }
}

pub fn cli_check_ok(path: &str) -> String {
    if es() {
        format!("Verificación correcta: {}", path)
    } else {
        format!("Check passed: {}", path)
    }
}

pub fn cli_running(path: &str) -> String {
    if es() {
        format!("Ejecutando {}", path)
    } else {
        format!("Running {}", path)
    }
}

pub fn cli_dependency_invalid(name: &str) -> String {
    if es() {
        format!("La dependencia '{}' debe declarar {{ path = \"...\" }}, {{ git = \"...\" }} o {{ cargo = \"...\" }}", name)
    } else {
        format!("Dependency '{}' must declare {{ path = \"...\" }}, {{ git = \"...\" }} or {{ cargo = \"...\" }}", name)
    }
}

pub fn cli_failed_run(program: &str, err: impl std::fmt::Display) -> String {
    if es() {
        format!("No se pudo ejecutar '{}': {}", program, err)
    } else {
        format!("Failed to run '{}': {}", program, err)
    }
}

pub fn cli_dependency_fetch_failed(url: &str) -> String {
    if es() {
        format!("No se pudo obtener la dependencia {}", url)
    } else {
        format!("Failed to fetch dependency {}", url)
    }
}

pub fn cli_dependency_build_failed(path: &str) -> String {
    if es() {
        format!("Cargo no pudo construir la dependencia {}", path)
    } else {
        format!("Cargo failed to build dependency {}", path)
    }
}

pub fn cli_dependency_added(name: &str) -> String {
    if es() {
        format!("Dependencia '{}' añadida", name)
    } else {
        format!("Added dependency '{}'", name)
    }
}

pub fn cli_build_up_to_date() -> &'static str {
    if es() {
        "El proyecto ya está actualizado."
    } else {
        "Project is up to date."
    }
}

pub fn cli_lint_ok(path: &str) -> String {
    if es() {
        format!("Lint OK: {}", path)
    } else {
        format!("Lint OK: {}", path)
    }
}

pub fn cli_dependency_removed(name: &str) -> String {
    if es() {
        format!("Dependencia '{}' eliminada", name)
    } else {
        format!("Removed dependency '{}'", name)
    }
}

pub fn cli_add_usage() -> &'static str {
    if es() {
        "uso: cyz add <nombre> [--git <url> | --path <ruta> | --cargo <ruta>] [--branch <b>] [--tag <t>] [--rev <r>]"
    } else {
        "usage: cyz add <name> [--git <url> | --path <path> | --cargo <path>] [--branch <b>] [--tag <t>] [--rev <r>]"
    }
}


pub fn sema_unvar_global(name: &str) -> String {
    if es() {
        format!("No se puede usar unvar en la variable global '{}'", name)
    } else {
        format!("Cannot unvar global variable '{}'", name)
    }
}

pub fn sema_unvar_handle(name: &str) -> String {
    if es() {
        format!("Use unptr/unref para liberar '{}'", name)
    } else {
        format!("Use unptr/unref to release '{}'", name)
    }
}

pub fn sema_unvar_has_handles(name: &str, handle: &str) -> String {
    if es() {
        format!("No se puede hacer unvar de '{}' mientras '{}' apunta a ella", name, handle)
    } else {
        format!("Cannot unvar '{}' while '{}' still points to it", name, handle)
    }
}

pub fn sema_unvar_type_mismatch(name: &str, expected: &str, got: &str) -> String {
    if es() {
        format!("unvar de '{}': se esperaba {}, se obtuvo {}", name, expected, got)
    } else {
        format!("unvar of '{}': expected {}, got {}", name, expected, got)
    }
}

pub fn sema_use_after_unvar(name: &str) -> String {
    if es() {
        format!("Variable '{}' ya fue liberada con unvar", name)
    } else {
        format!("Variable '{}' was already released with unvar", name)
    }
}

pub fn sema_already_unvarred(name: &str) -> String {
    if es() {
        format!("'{}' ya fue liberada con unvar", name)
    } else {
        format!("'{}' was already unvarred", name)
    }
}
