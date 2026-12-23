import { EngineError } from "../engine.js";

// Exact raw-module signatures of the pinned release's Wasm module; audit them
// against hegel.h on every engine bump. I = i32, L = i64, D = f64. JS arity
// checks cannot verify Wasm types.
export const signatures = {
  output_stderr_callback: "",
  context_new: "",
  context_free: "I",
  context_last_error: "II",
  settings_new: "II",
  settings_free: "II",
  settings_set_test_cases: "IIL",
  settings_set_verbosity: "III",
  settings_set_seed: "IILI",
  settings_set_derandomize: "III",
  settings_set_database: "III",
  settings_set_database_key: "III",
  settings_set_suppress_health_check: "III",
  settings_set_report_multiple_failures: "III",
  settings_new_for_profile: "III",
  settings_set_stop_on_first_failure: "III",
  settings_set_show_statistics: "III",
  settings_set_unbounded_choices: "III",
  settings_set_print_blob: "III",
  settings_set_phases: "III",
  settings_set_backend: "III",
  settings_set_nondeterminism_strictness: "III",
  settings_set_test_location: "IIIIII",
  settings_register_profile: "III",
  set_default_profile: "II",
  settings_get_verbosity: "III",
  settings_get_phases: "III",
  settings_get_print_blob: "III",
  settings_get_report_multiple_failures: "III",
  settings_get_test_cases: "III",
  settings_get_seed: "IIII",
  settings_get_derandomize: "III",
  settings_get_database: "III",
  settings_get_suppress_health_check: "III",
  settings_get_stop_on_first_failure: "III",
  settings_get_show_statistics: "III",
  settings_get_unbounded_choices: "III",
  settings_get_backend: "III",
  settings_get_nondeterminism_strictness: "III",
  run_start: "IIIII",
  run_start_blob: "IIIIII",
  next_test_case: "III",
  run_result: "III",
  run_result_free: "II",
  run_free: "II",
  test_case_free: "II",
  test_case_wants_output: "III",
  test_case_wants_detail: "III",
  test_case_clone: "III",
  test_case_block: "IILI",
  test_case_set_worker: "IIL",
  note: "III",
  target: "IIDI",
  event: "III",
  event_value: "IIDI",
  label_from_name: "III",
  label_combine: "IIII",
  test_case_printer: "IIII",
  printer_options_new: "II",
  printer_options_set_max_width: "IIL",
  printer_options_free: "II",
  printer_new: "III",
  printer_free: "II",
  printer_text: "III",
  printer_hard_break: "II",
  printer_begin_group: "IILI",
  printer_end_group: "III",
  printer_breakable: "III",
  printer_if_break: "III",
  printer_comment: "III",
  printer_shift_indent: "IIL",
  printer_reflow: "IIII",
  printer_begin_speculative: "II",
  printer_commit_speculative: "II",
  printer_abort_speculative: "II",
  printer_deferred: "III",
  printer_is_live: "III",
  printer_resolve: "II",
  printer_value: "III",
  printer_value_result_free: "II",
  generate_boolean: "IIDIII",
  generate_integer: "IILLI",
  generate_integer_big: "IIIIIIIII",
  generate_float: "IIIDDIIIIDI",
  generate_bytes: "IILLI",
  generate_bytes_result_free: "II",
  string_generator_text: "ILLIIIIIIIIII",
  string_generator_regex: "IIIII",
  string_generator_email: "II",
  string_generator_url: "II",
  string_generator_domain: "ILI",
  string_generator_free: "II",
  generate_string: "IIII",
  owned_string_free: "II",
  grammar_builder_new: "III",
  grammar_builder_file: "IIII",
  grammar_builder_provide: "IIII",
  grammar_builder_free: "II",
  grammar_new: "IIILIIIII",
  grammar_free: "II",
  grammar_draw_new: "IILI",
  grammar_draw_next: "IIII",
  grammar_draw_provide: "III",
  grammar_draw_result: "III",
  grammar_draw_free: "II",
  date_options_new: "II",
  date_options_free: "II",
  date_options_set_weekdays: "III",
  date_options_set_months: "III",
  generate_date: "IIIIII",
  generate_time: "IIIIII",
  generate_datetime: "IIIIII",
  generate_timestamp: "IIIIII",
  generate_offset: "IIIIIII",
  validate_date: "IIII",
  validate_time: "IIII",
  validate_datetime: "IIII",
  validate_timestamp: "IIII",
  validate_offset: "IIIII",
  timezone_info: "III",
  timezone_spec_new: "II",
  timezone_spec_free: "II",
  timezone_spec_set_names: "IIII",
  timezone_spec_set_source: "III",
  timezone_spec_set_links: "III",
  timezone_spec_set_legacy: "III",
  timezone_spec_validate: "II",
  zone_source_new: "II",
  zone_source_add_tzif: "IIIII",
  zone_source_add_zone: "IIII",
  zone_source_add_link: "IIII",
  zone_source_declare: "IIII",
  generate_timezone: "IIII",
  zoned_spec_new: "II",
  zoned_spec_free: "II",
  zoned_spec_set_civil_bounds: "IIII",
  zoned_spec_set_instant_bounds: "IIII",
  zoned_spec_set_precision: "III",
  zoned_spec_set_imaginary: "III",
  zoned_spec_set_ambiguous: "III",
  zoned_spec_validate: "II",
  generate_zoned_datetime_for_zone: "IIIIII",
  span_spec_new: "II",
  span_spec_free: "II",
  span_spec_set_unit_bounds: "IIILL",
  span_spec_set_sign: "III",
  span_spec_validate: "II",
  generate_span: "IIII",
  generate_uuid: "IIIII",
  generate_ipv4: "III",
  generate_ipv6: "III",
  start_span: "IIL",
  stop_span: "III",
  new_collection: "IILLI",
  collection_more: "IIII",
  collection_reject: "IIII",
  collection_free: "II",
  new_repeat: "III",
  repeat_more: "IIII",
  repeat_failed: "III",
  repeat_free: "II",
  mark_complete: "IIIIII",
  new_pool: "III",
  pool_add: "IIII",
  pool_generate: "IIIII",
  pool_restore: "IIIL",
  pool_free: "II",
  new_recursion: "IILLI",
  recursion_branch: "IIILI",
  recursion_leaf: "III",
  recursion_retry: "III",
  recursion_finish: "III",
  recursion_free: "II",
  new_state_machine: "IILLLI",
  state_machine_add_rule: "IIIIDII",
  state_machine_add_invariant: "IIIII",
  state_machine_start: "IIII",
  state_machine_next_group: "IIIII",
  state_machine_next_rule: "IIILI",
  state_machine_rule_rejected: "IIIL",
  state_machine_should_check_invariant: "IIILI",
  pause_faults: "II",
  unpause_faults: "II",
  state_machine_free: "II",
  run_result_status: "III",
  run_result_error: "III",
  run_result_error_kind: "IIII",
  run_result_failure_count: "III",
  run_result_failure: "IIII",
  failure_free: "II",
  failure_origin: "III",
  failure_reproduction_blob: "III",
  failure_caveat: "III",
  failure_output: "III",
  version: "II",
  set_unicode_version: "II",
  antithesis_setup_complete: "I",
  tzdb_version: "II",
  format_date: "III",
  format_time: "III",
  format_datetime: "III",
  format_timestamp: "III",
  format_offset: "III",
  format_span: "III",
  format_zoned_datetime: "IIII",
} as const;

export type Operation = keyof typeof signatures;

/** Operations whose Wasm export returns nothing (struct results go through an sret pointer). */
export const voidOperations: ReadonlySet<Operation> = new Set<Operation>(["context_last_error"]);
export type Argument = number | bigint;
export type RawFunction = (...args: Argument[]) => number;

export interface Allocator {
  memory: WebAssembly.Memory;
  alloc(size: number, align: number): number;
  dealloc(ptr: number, size: number, align: number): void;
}

export function u32(value: number): number {
  if (!Number.isInteger(value) || value < 0 || value > 0xffffffff) {
    throw new EngineError(`Invalid wasm32 unsigned integer: ${value}`);
  }
  return value;
}

export function u64(value: number | bigint): bigint {
  if (typeof value === "number" && (!Number.isSafeInteger(value) || value < 0)) {
    throw new EngineError(`Invalid u64 integer: ${value}`);
  }
  const result = BigInt(value);
  if (result < 0n || result > 0xffffffffffffffffn) {
    throw new EngineError(`Invalid u64 integer: ${value}`);
  }
  return result;
}

export class WasmAbi implements Allocator {
  readonly memory: WebAssembly.Memory;
  private readonly functions: Record<Operation, RawFunction>;
  private readonly allocate: RawFunction;
  private readonly deallocate: RawFunction;

  constructor(exports: WebAssembly.Exports) {
    if (!(exports.memory instanceof WebAssembly.Memory)) {
      throw new EngineError("Wasm export memory is missing or invalid");
    }
    this.memory = exports.memory;
    const requireFunction = (name: string, arity: number): RawFunction => {
      const value = exports[name];
      if (typeof value !== "function" || value.length !== arity) {
        throw new EngineError(`Missing or incompatible Wasm export ${name}`);
      }
      return value as RawFunction;
    };
    this.allocate = requireFunction("hegel_alloc", 2);
    this.deallocate = requireFunction("hegel_dealloc", 3);
    this.functions = Object.fromEntries(
      Object.entries(signatures).map(([name, signature]) => [
        name,
        requireFunction(`hegel_${name}`, signature.length),
      ]),
    ) as Record<Operation, RawFunction>;
  }

  private invoke(fn: RawFunction, args: Argument[]): unknown {
    try {
      return fn(...args);
    } catch (cause) {
      throw new EngineError("Wasm engine call trapped", { cause });
    }
  }

  private i32(result: unknown, message: string): number {
    if (
      typeof result !== "number" ||
      !Number.isInteger(result) ||
      result < -0x80000000 ||
      result > 0x7fffffff
    ) {
      throw new EngineError(message);
    }
    return result;
  }

  call(op: Operation, ...args: Argument[]): number {
    const signature = signatures[op];
    if (args.length !== signature.length) throw new EngineError(`Invalid arity for ${op}`);
    args.forEach((value, i) => {
      const type = signature[i];
      const valid =
        type === "L"
          ? typeof value === "bigint" &&
            value >= -0x8000000000000000n &&
            value <= 0xffffffffffffffffn
          : typeof value === "number" &&
            (type === "D" ||
              (Number.isInteger(value) && value >= -0x80000000 && value <= 0xffffffff));
      if (!valid) throw new EngineError(`Invalid ${type} argument ${i} for ${op}`);
    });
    const result = this.invoke(this.functions[op], args);
    if (voidOperations.has(op)) {
      if (result !== undefined) throw new EngineError(`Unexpected result from ${op}`);
      return 0;
    }
    return this.i32(result, `Invalid i32 result from ${op}`);
  }

  alloc(size: number, align: number): number {
    const result = this.invoke(this.allocate, [size, align]);
    return this.i32(result, "Invalid Wasm allocation pointer") >>> 0;
  }

  dealloc(ptr: number, size: number, align: number): void {
    this.invoke(this.deallocate, [ptr, size, align]);
  }
}
