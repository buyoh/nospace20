# Version

## x.x.x (WIP)

TODO: Update Cargo.toml.

MAJOR

- Language: Only a `__main` declared in the root scope is the entry point. A `__main` declared in a function or block is no longer used (previously it was picked when there was none in the root scope); such programs now fail with `__main function not found`
- Language: A block whose last statement is a declaration (of any kind: `let:`, `static:`, `func:`, `struct:`, `constexpr:`, ...) is now void, so using it as a value is a compile error (`cannot use void expression as a value`). Previously its value was the initial value of the declaration (or the value of the preceding expression for declarations such as `func:`). A block ending with a `namespace:` takes the type of the last statement of the namespace body. The same applies to if branches, for condition blocks, and constexpr blocks (`constexpr block has no value`)

MINOR

- Language: `final:` requires an initial value. `final: x;` and `final: a[3];` are now syntax errors (`final variable '...' requires an initial value`)
- Language: Add the built-in function `__exit()`, which stops the program immediately (it emits the Whitespace `end` instruction). It takes no arguments and returns void
- Language: The array size of a variable declaration can be a constexpr expression (`constexpr: N(4); let: a[N];`, `let: b[N + 1]([1, 2]);`). It is evaluated with the same rules as a constexpr expression in the scope of the declaration

PATCH

- Compiler: `>` and `<=` now evaluate the left operand before the right operand like the other binary operators (previously the right operand was evaluated first, so side effects of the operands such as `__puti(1) > __puti(2)` ran in reverse order). The optimized form (`--opt condition-opt`) is fixed as well
- Compiler: A `__main` with arguments is a semantic error (`function '__main' cannot have arguments`; previously it failed at run time with a stack underflow). The error points to the declaration, including a `__main` created by a template instantiation (`alias: __main(...)`)
- Spec: Fix docs/spec.md: `||` returns 1 (not the value of its left operand), arrays can be `final`, the string initializer example compiles, and the escape table lists `\"`
- Spec: Describe the left-to-right evaluation order of binary operators, the rules for the entry point `__main`, and that `final:` requires an initial value
- Spec: Describe how this repository's toolchain behaves at the end of input and for uninitialized values (docs/spec.md Appendix and docs/spec-whitespace.md): on whitespace20, `__getc()` returns 0 and `__geti()` is a runtime error at the end of input, and global and static variables without an initial value read as 0 in the default heap mode (not with `--strict-heap` / `--randomize-heap`, and not for local variables, block variables or `__alloc` memory)
- Tools: Add the self-hosting compiler prototype nsc (tools/selfhost; a nospace20 to Whitespace compiler written in a subset of nospace20) with its bootstrap, E2E and differential fuzzing scripts. nsc supports `__exit()` and constexpr array sizes and uses them itself

## 5.0.0

MAJOR

- Language: Referring to a non-static variable of an enclosing function or block from a function body is now always a semantic error (`cannot reference non-static variable '...' declared outside the function`). Previously the variable was skipped and the name silently resolved to a static or global variable of the same name further outside (or failed with `undefined variable` if there was none)

- Language: Names are resolved scope by scope regardless of their kind: an inner variable or constexpr hides an outer function of the same name, and an inner function hides an outer variable or constexpr. A name whose kind does not fit its position is a semantic error (`'f' is a function and cannot be used as a value`, `'x' is not a function`) instead of being skipped. Programs that used the same name for a variable and a function in nested scopes (e.g. a parameter named like its function calling the function recursively) no longer compile
- Language: Duplicate constexprs in the same scope, and a constexpr or an alias with the same name as a variable, a function, a constexpr or an alias of the same scope are now a semantic error (`the name '...' is already used`). Previously a later constexpr silently replaced the earlier one, an alias won over a constexpr, and a function could share its name with a constexpr or an alias
- Language: The target of an alias is resolved from where the alias is declared (its scope and namespace) instead of where the alias is used. A declaration with the name of the target at the place of use no longer changes what the alias refers to (`let: x(1); alias: y(x); func: __main() { { let: x(2); __puti(y); }; }` prints 1, was 2), and an alias in a namespace refers to the identifier of that namespace also when it is imported into a namespace that has an identifier of the same name. Using an alias of a non-static variable of an enclosing function or block from a function body is an error

MINOR

- Language: A variable (including a function parameter and a repeat counter) declared in an inner scope hides a constexpr or an alias of the same name in an outer scope (previously declaring such a variable was the error `variable '...' conflicts with ...`). The variable also hides it in its own initializer and before its declaration

PATCH

- Language: A constexpr expression, a constexpr block and a constexpr parameter of a template can refer to a constexpr of an outer scope, also through an alias (e.g. `constexpr: A(1); func: f() { constexpr: B(A + 1); }`, `alias: add_k(add_n, K);`; was `'A' is not a compile-time constant` / `is not defined in constexpr block`). The names are looked up by the same rule as in expressions: a variable or a function found first (e.g. a variable of the same scope hiding an outer constexpr) is `not a compile-time constant`
- Language: A constexpr block can refer to any constexpr of the same scope regardless of the names (previously only to the ones evaluated before it in name order), and a local variable of the block with the name of a constexpr can be assigned
- Language: A constexpr expression in a namespace finds a constexpr of its own namespace before one of the same name outside the namespace (`constexpr: x(1); namespace: N { constexpr: x(2); constexpr: y(x); }`: `N$y` is 2, was 1)
- Language: A variable declared in a namespace inside the body of a function of a namespace no longer silently initializes a variable of the same name in an outer scope; it is `undefined variable` like the other cases of this known limitation (`let: x(7); namespace: A { func: f() { namespace: N { let: x(1); } } }`)
- Language: A chain of aliases inside a namespace (e.g. `namespace: N { let: x(3); alias: b(x); alias: a(b); }`) no longer fails with `undefined variable`
- Language: A local variable is found before an imported alias of the same name (previously the imported alias won)
- Language: An alias in a namespace can be used by its qualified name from outside the namespace also when its target is written without the namespace (e.g. `namespace: M { let: y(4); alias: p(y); }` and `M$p`; was `undefined variable`)
- Tools: Add tools/version-diff-report to report how the results of the tests changed between adjacent versions (JSON data and HTML report)
- Tools: Generate the HTML of tools/version-diff-report and the profile report with Jinja2 templates. The profile report moves from `tools/profile-report.py` to `tools/profile-report/run.sh` (Python 3.10+, creates its own venv on the first run; arguments are unchanged)
- Tools: Add `reports/` for the generated reports: the profile reports move from `profile-reports/` to `reports/profile/` (the HTML is committed too), and tools/version-diff-report writes the HTML to `reports/version-diff/` (without the working tree pair; with `--include-wip` to `reports/version-diff/var/report/`) and its work directory to `reports/version-diff/var/` (was `tmp/version-diff-report/`). `render` accepts `--include-wip`
- Tools: The profile comparison report shows inputs with the same label (e.g. `a/p.json` and `b/p.json` without `--label`) as separate columns (previously the later input overwrote the earlier one in both columns), and reports an unreadable input or a JSON whose top level is not an object as an error instead of a traceback
- Semantic analyzer: Build the scope resolvers of for statements and namespaces with helper methods, and move the merged import table into the resolver instead of copying it (internal cleanup, no behavior change)
- Semantic analyzer: Add source locations to the errors from struct definition resolution (`recursive struct definition`, `field '...' cannot be void`, `size of struct '...' is too large`, `size of a field in '...' is too large`, `undefined struct type` of a field) and to `total size of variables in a scope is too large`
- Semantic analyzer: Report a recursive struct definition only once per cycle (previously the same error was repeated, e.g. 8 times for `struct: P(a@Q); struct: Q(b@P);`)
- Semantic analyzer: Allow a struct declared in a function or block body to use an outer struct as a field type (previously `missing struct definition`)
- Semantic analyzer: Reject struct fields whose size is 0 (`field '...' in '...' has size 0` for a field of an empty struct type, `cannot be void` for an array of void such as `a@void[3]`). Previously the resolution stopped silently or the program compiled without an error
- Build: Replaced the unmaintained `serde_yaml` dependency with `yaml_serde` (used by the test generator and `ws_profiler` example)

## 4.2.0

MAJOR

- Language: Remove block aliases (`alias: name { ... };`); defining one is now a syntax error. Use `func:` instead. Identifier aliases and template instantiation are unchanged

MINOR

- whitespace20: Support the Slide instruction (Whitespace v0.3). A negative argument is a stack underflow error (reserved)
- Language: Declaring a variable (including a function parameter and a repeat counter) whose name resolves to a constexpr or an alias at that point is now a semantic error (previously the variable could not be referred to by its name, and a repeat counter silently used the aliased variable)
- Language: `return: value;` inside expressions (e.g. call arguments, operands, indexes), variable initializers, while conditions and namespaces in a function body is now taken into account when inferring the return type (previously the function was inferred as void and failed with `cannot use void expression as a value` when its result was used). Such a function that does not return a value on every path is now a `mixed return types` error, like `if: c { return: 5; };` at the end of a function. A function ending with a namespace whose body returns a value returns int
- Library: Remove `ValidationError`, `NospaceError::Validation` and `CompileStage::Validation` (no longer produced by the library; the nospace20 CLI reports `--target json` with its own error type)

PATCH

- Compiler: Inline the logical NOT operator and stop emitting the built-in comparator routines (fewer instructions)
- Compiler: `--opt condition-opt` folds a leading `!` of if / while / for conditions into the branch instead of computing 0/1 (fewer instructions)
- Compiler: An assignment used as a value (e.g. `y = (a[i] = v)`) no longer evaluates the index, the dereferenced address or the struct base of the target twice (side effects ran twice)
- Compiler: Use the Slide instruction to drop temporary values in the fsba allocator and in mid-expression return (fewer instructions; the output requires a Whitespace v0.3 interpreter, as it already did for Copy in the fsba allocator)
- Compiler: Function prologues copy arguments with Copy and drop them with Slide (fewer instructions per call)
- Compiler: Function epilogues drop the return frame values with Slide (fewer instructions per return)
- Compiler: The fsba general allocator keeps the requested size on the stack instead of a heap temporary (fewer instructions)
- whitespace20: Copy with an out-of-range index is now a stack underflow error on every platform (was truncated to a smaller index or trapped on WASM)
- Language: Indexing an alias of an array (e.g. `alias: y(arr); y[i]`) and casting it to a struct no longer fail with `undefined variable` or silently use an outer array of the same name; indexing a name that resolves to a constexpr is now an error (previously it silently used a hidden variable of the same name)
- Parser: Source locations of a construct cut off by end of input now point at the last token (was 0 for expressions and the statement start for statements)
- Language: The `cannot use void expression as a value`, `cannot use non-int expression as a value`, `mixed return types`, `undefined struct type` (in a variable declaration or a cast) and `circular constexpr reference` semantic errors now report their location


## 4.1.0

Summary:

- Fixed an issue where certain control constructs could be used in unintended locations.
- Fixed an issue where assignments to struct fields and invalid assignment targets were silently ignored.
- Fixed an issue where the initialization syntax for static variables behaved in an unintended manner.

MINOR

- Language: static variables can be declared in block scopes (previously their initializers were ignored and their values were not kept). All static variables are initialized before __main in source order, followed by root-level let variables; previously function statics were initialized per function after root statics. Statics of unused functions are always initialized, also with --opt dead-code. If the static variables do not fit in the global region, compilation fails with `total size of global and static variables is too large`
- Language: Initializers of static variables cannot reference non-static variables declared outside the initializer (function arguments, local variables, variables of root-level blocks), and cannot use return or break / continue targeting a loop outside the initializer (previously they compiled and read undefined values or crashed at runtime)
- Language: The left-hand side of an assignment must be a variable, an array element, a struct field or a dereference; other expressions (e.g. `x + 1 = 1`, `x = 1 = 2`), struct values and constexpr names are now semantic errors (previously the assignment, including its right-hand side, was silently dropped, or failed in the Whitespace code generator)
- Language: `&` can be applied to struct fields (e.g. `&s.f`, `&s.g[i]`) and to aliases of variables. `&C` where `C` is a constexpr is an error even if a local variable of the same name exists (previously it returned the address of the local variable). The index of `&arr[i]` cannot be a void expression
- Library: The result of semantic analysis is the new type `Program` (root scope, all functions, initialization statements and the global region size).
- Library: Remove `CompileTarget::Json`, `CompileProperty::validate`, the unused `ValidationError` variants `UnsupportedStd` / `IncompatibleOptions` / `InvalidExtension`, and `compiler_ws::memory::MemoryLayout` (use the constants in `compiler_ws::memory::heap_layout`). Add `CompileTarget::output_format`. nospace20 `--target json` is still reported as `--target=json is not yet implemented`
- WASM `WasmWhitespaceVM`: `max_memory_cells` that is not a non-negative integer up to 4294967295 (a negative number, a fraction, NaN, an infinity or a larger value) is an error in `new`, `fromWhitespace` and `fromWhitespaceInteractive` (previously it was converted to u32 by wrapping, e.g. `-1` became 4294967295)

PATCH

- Language: Initializer lists and string initializers of static arrays run once before __main (previously the elements were re-assigned each time the declaration was executed, and root static arrays were filled after the other statics). final arrays can be initialized with an initializer list
- Language: In a namespace, a local variable shadows the same-named variable of the enclosing namespace or an imported namespace, and a local constexpr shadows the same-named constexpr (previously the namespace or imported identifier was found first)
- Compiler: return in a root-level block, return without a value in a block or for-init of an int function, and break / continue outside a loop in a function are now semantic errors (previously they compiled, or failed in the Whitespace code generator)
- Semantic analyzer: The error `the name '...' is already used` now shows the line and column of the duplicate declaration (for a duplicate function argument, the position of the function declaration)
- WASM `WasmWhitespaceVM.fromWhitespace` / `fromWhitespaceInteractive`: A Whitespace parse error uses the display message (e.g. `Whitespace parse error: invalid command for IMP 'IO' at position 2` instead of the Debug format `InvalidCommand { ... }`)
- Compiler: Assignments to struct fields (`s.f = v`, `s.g[i] = v`) were silently dropped
- Language: Initializing a variable whose name is also an outer constexpr or alias now initializes the declared variable (previously the initialization was silently dropped for a constexpr, or was written to the aliased variable for an alias). Note: a repeat counter with the same name as an outer alias is initialized as a new variable while its condition and increment still refer to the aliased variable
- Parser: The end position of an expression cut off at the end of input no longer precedes its start position (internal location only; error output is unchanged)

## 4.0.0

Summary:

- Remove the direct interpreter from nospace20. To run a nospace directly, use `tools/nsrun.sh` (Unix like systems only).
- whitespace20 follows the wsc-compatible input handling.

MAJOR

- CLI: Remove the direct interpreter and `--mode` / `--ignore-debug` from nospace20. nospace20 is now a compiler only: `nospace20 x.ns` writes Whitespace to stdout (previously it ran the program). Run the output with whitespace20, passing the same `--std-ext` to both (e.g. `nospace20 --std-ext debug x.ns -o x.ws && whitespace20 --std-ext debug x.ws`), or use `tools/nsrun.sh x.ns` to compile and run at once (the debug extension is enabled unless `--ignore-debug`). Compared with the former run mode: runtime error messages are those of the Whitespace VM, the `main returns: N` / `main exited` lines are no longer printed, misuse of `__alloc` / `__free` (freed or out-of-range access, invalid free, invalid size) is no longer detected, using `__alloc` / `__free` with `--no-std-ext` is a compile error, and `--debug` trace results are written by `whitespace20 --debug` to stderr
- CLI: nospace20 `--debug` only prints the output file name; a missing `__main` is reported as `__main function not found`
- whitespace20: The memory limit is 16,777,216 cells by default (was unlimited; `--max-memory-cells 0` for unlimited)
- Whitespace VM / whitespace20 / WASM: `__geti` (InputNumber) reads one line and parses it like wsc: surrounding Unicode whitespace is trimmed, an optional `+` / `-` sign, decimal digits, and `_` separators after the first digit (`1_000`). Empty lines, more than one number on a line and values outside i64 stop with the new runtime error `invalid number input: "<line>"`; end of input stops with `I/O error: unexpected end of input`. Interactive stdin (WASM) now decodes the line as UTF-8 instead of Latin-1
- WASM `WasmWhitespaceVM.fromWhitespace` / `fromWhitespaceInteractive`: A memory limit of 4,194,304 cells is now applied by default, the same as `new` (was unlimited; pass `max_memory_cells: 0` for unlimited)
- Library: Add `WsRuntimeError::InvalidNumberInput`. Remove `ExecutionMode`, `CompileProperty::mode`, `CompileProperty::ignore_debug` and `ValidationError::CompileOnlyOption`
- WASM: Remove `WasmNospaceVM`. Use `WasmWhitespaceVM` (constructed from nospace source) instead; pass `["debug", "alloc"]` as `std_extensions` for the previous default (`["alloc"]` for the previous `ignore_debug`). `getReturnValue()` / `isFailed()` have no replacement, `flushStdout()` / `getTraced()` are `flush_stdout()` / `get_traced()`, and `total_steps()` counts Whitespace instructions
- Library: Remove the direct interpreter API (`interpret`, `interpret_with_env`, `interpret_func`, `interpret_func_with_env`, `interpret_func_testing`, `interpret_func_testing_randomize`, `interpret_func_with_io`, `Environment`, `EnvironmentConfig`, `InterpretError`, `NospaceVM`, `StepResult`, `NospaceError::Interpret`, `CompileStage::NospaceExecution`) and `algorithm::hash::lcg_hash_with_offset`

MINOR

- WASM `WasmWhitespaceVM`: Add the optional arguments `strict_heap` / `randomize_heap` to `new`, `fromWhitespace` and `fromWhitespaceInteractive` (same as whitespace20 `--strict-heap` / `--randomize-heap`). `fromWhitespace` / `fromWhitespaceInteractive` also accept `std_extensions` (`"debug"` enables the debug extension of the VM; `"alloc"` is accepted and has no effect) and `max_memory_cells`, in the same order as the tail of `new`
- whitespace20: Accept `-` as the source file (read the Whitespace source from stdin; give the program's input with `--input`)
- Library: Add `analyze_source` / `compile_source` (nospace source to `Scope` / Whitespace, shared by the CLI, WASM and tests), the `runner` module (`build_vm`, `run_vm_to_end`, `run_ws_to_end`, `WsRunOptions`, `RunIo`, `WsRunOutcome`, `WsRunError`), `WhitespaceVM::try_flush` and the `SharedWriter` re-export
- Tools: Add `tools/nsrun.sh`, which compiles a nospace program and runs it on whitespace20 without temporary files

PATCH

- whitespace20: A failure to flush stdout at exit (e.g. `> /dev/full`) is now reported with exit code 1 (was exit 0)
- WASM `compile` / `WasmWhitespaceVM::new`: An invalid optimization pass name is reported before syntax errors in the source
- nospace20: A failure to write the output to stdout (e.g. `> /dev/full`, closed pipe) is now reported with exit code 1 (was a panic or exit 0)

## 3.2.0

MINOR

- Whitespace VM / whitespace20: Add an optional memory limit counted in cells (heap addresses + data stack + return addresses). whitespace20 `--max-memory-cells` (unlimited by default); stops with `memory limit exceeded: N cells`
- Whitespace VM / compiler: Add the debug extension API `-13` for `__clog`. With `--std-ext debug`, `__clog(x)` writes `__clog: x` to stderr in whitespace20 (separate from the program's stdout; discarded in WASM). Without the debug extension, `__clog` is still a no-op in Whitespace
- WASM `WasmWhitespaceVM::new`: Accept `opt_passes` and `max_memory_cells`
- WASM `WasmWhitespaceVM`: Runtime errors from `step()` use the display message (e.g. `division by zero` instead of `DivisionByZero`)
- WASM `WasmWhitespaceVM::new`: A memory limit of 4,194,304 cells is now applied by default (pass `max_memory_cells: 0` for unlimited). `fromWhitespace` / `fromWhitespaceInteractive` stay unlimited

PATCH

- WASM `WasmWhitespaceVM::new`: The debug extension passed in `std_extensions` is now applied to the VM (previously `__trace` was not recorded and `__assert` never failed). Programs that pass `["debug"]` may now stop with an assertion error
- whitespace20 / Whitespace VM: InputChar / InputNumber now write the heap through the same path as Store (debug extension API addresses apply to input, and profiler heap statistics `heap_store_*` now include input writes)

## 3.1.0

MINOR

- Language: Functions can be declared in block scopes (`{}`, `if` / `while` / `for` / `repeat` bodies, block aliases). They are visible only inside the block and cannot read non-static variables of enclosing blocks (block `static` variables are not accessible yet)

PATCH

- Semantic analyzer: Fix an internal panic when a function is declared inside a function in a namespace
- Semantic analyzer: A nested function no longer takes the final flag from a same-named non-static variable of its enclosing function
- Semantic analyzer / compiler: Report an error instead of panicking or silently wrapping when the size of arrays, structs or variables overflows
- Compiler: Fix return / break / continue inside an expression (e.g. a block expression) leaving intermediate values on the stack

## 3.0.0

Various bug fixes and improvements

MAJOR

- Interpreter: NospaceVM stays stopped after a runtime error (later `step()` calls return the same error) and honors `max_expression_count`; WASM `WasmNospaceVM.isFailed()` added
- WASM: `compile()` now applies the peephole optimization for `["all"]` / `["peephole"]` (same output as the CLI); `getOptions().optPasses` includes `peephole`
- Optimizer: Pass names are defined once (`optimizer::PASS_NAMES` / `OptimizationOptions::from_pass_names`) and shared by the CLI and WASM

MINOR

- CLI: Compile errors are printed to stderr (were printed to stdout)
- CLI: Fail when stdin cannot be read (e.g. invalid UTF-8) instead of treating it as an empty source
- CLI: `--version` shows the package version (was fixed at 0.1.0)
- CLI: `--target` / `--output` with `--mode run` is an error (was silently ignored). `CompileProperty.target` is now `Option<CompileTarget>`
- whitespace20: Print parse and runtime errors with their readable messages
- CLI: `--mode run` now executes on NospaceVM (explicit stack machine). Deep recursion no longer aborts with a stack overflow; runtime errors are reported as `error: ...` with exit code 1 instead of a panic
- `__putc` / OutputChar: Output 0-255 as a raw byte (was UTF-8 encoded Latin-1) and 256+ as a UTF-8 code point; invalid values are runtime errors

PATCH

- Parser: Fix infinite loop and unbounded memory use on an invalid token in a function call / struct literal argument list (e.g. `f(;`)
- Interpreter: Static variables are accessed directly in their static storage instead of being copied into each call frame. Updates made during recursion are no longer lost, pointers to static variables stay valid across calls, recursive nested functions update the parent's statics correctly, and `__main` statics keep their initializer value (tree-walking interpreter)
- Interpreter: NospaceVM no longer corrupts variable resolution after `return` from inside a `for` loop
- whitespace20: Distinguish labels by their exact Space/Tab sequence (labels such as `ST` and `TT` no longer collide)
- whitespace20: Reject numbers outside the 64-bit signed range as a parse error instead of panicking, and parse `i64::MIN` correctly
- whitespace20: Arithmetic overflow now wraps (64-bit two's complement) instead of panicking or depending on the build profile
- Interpreter: Free scope memory on leaving a function/block so long loops no longer grow memory without bound
- Spec: State that the integer range and overflow behavior are implementation-dependent; describe this implementation's behavior in a new Appendix
- Interpreter: NospaceVM reports runtime errors (division by zero, assertion failure, invalid memory access, invalid free, output errors such as broken pipe) as `StepResult::Error` instead of panicking; WASM no longer traps on them
- Interpreter: `__alloc` rejects negative sizes and sizes over 16777216 words as a runtime error instead of panicking / aborting on allocation failure
- Interpreter: NospaceVM limits the number of frames (default 1,000,000) and reports `stack overflow` for runaway recursion
- Interpreter: NospaceVM reports assignment to a non-assignable left value as a runtime error instead of panicking
- Interpreter: NospaceVM returns no value (`main exited`) when `__main` ends without `return`, matching the tree-walking interpreter
- Parser: Limit syntax nesting depth to 128 (parentheses, unary/binary/postfix operator chains, type specs, blocks, `else: if:` chains, `repeat:`, ...) and report `nesting too deep` instead of overflowing the stack
- WS compiler: Fix variables in root-level blocks and in function static initializers being placed at the same addresses as global/static variables or the allocator area; fix static variables accessed from nested blocks in a function resolving to a wrong address
- Semantic analyzer: Reject function declarations in block scopes (`{}`, `if` / `while` / `for` / `repeat` bodies, block aliases) as a compile error. They were previously accepted and calls resolved to an unrelated function (inside a namespaced function, they caused an internal panic)

## 2.0.0

tag: v2.0.0

- Lang: Fix array postfix-subscript desugaring rule to `*(&expr + i)`
  - Previous version desugared `expr[i]` to `*(expr + i)`, which assumed `expr` was a pointer. The new rule `*(&expr + i)` correctly handles both array names and pointer expressions.

## 1.2.0

tag: v1.2.0

- Add `import:` feature that is similar to `using namespace` in C++ and `include` in Ruby.

## 1.1.1

tag: "N/A"

- Lang: Fix array type acceptance in semantic analysis
  - An array element was not able to be used in value context.

## 1.1.0

tag: v1.1.0

- Lang: Add `namespace` feature
- Lang: Add explicit type system
- Lang: Add `struct` feature
- Other: Add examples
  - `e2-00-shortest-path`
  - `e1-02-union-find`

## 1.0.0

tag: v1.0.0

## Semver

- MAJOR version is incremented when there are incompatible API changes.
- MINOR version is incremented when functionality is added in a backwards-compatible manner.
- PATCH version is incremented when backwards-compatible bug fixes are made.
