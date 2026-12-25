use riscv_analysis_cli::wrapper::TestCase;

use std::fs;
use std::path::{absolute, Path, PathBuf};

use assert_cmd::Command;

const TESTS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");

fn rva_bin() -> Command {
    let mut command = Command::cargo_bin("rva").unwrap();
    command.current_dir(TESTS_DIR);
    command
}

fn in_tests_dir(path: impl AsRef<Path>) -> PathBuf {
    Path::new(TESTS_DIR).join(path)
}

fn file_to_path(path: Option<String>) -> PathBuf {
    absolute(in_tests_dir(path.unwrap())).unwrap()
}

// Check if the paths refer to the same file, since they may not have equal
// content. For example /full/to/a.s and a.s could refer to the same file.
fn with_absolute_paths(mut case: TestCase) -> TestCase {
    let absolute = |file: &mut Option<String>| {
        *file = Some(file_to_path(file.take()).display().to_string());
    };
    for diagnostic in &mut case.diagnostics {
        absolute(&mut diagnostic.file);
        for related in &mut diagnostic.related {
            absolute(&mut related.file);
        }
    }
    case
}

fn run_test(asm: PathBuf, results: PathBuf) {
    run_test_with_args(asm, results, &[]);
}

fn run_test_with_args(asm: PathBuf, results: PathBuf, args: &[&str]) {
    let mut bin = rva_bin();
    let cmd = bin.arg("lint").arg("--json").arg(asm).args(args);

    let actual_json = String::from_utf8(cmd.output().unwrap().stdout).unwrap();
    let actual: TestCase = serde_json::from_str(&actual_json).unwrap();

    let expected_str = fs::read_to_string(in_tests_dir(results)).unwrap();
    let expected: TestCase = serde_json::from_str(&expected_str).unwrap();

    assert_eq!(with_absolute_paths(actual), with_absolute_paths(expected));
}

/// Run `rva fix` on `asm` and compare its output with the `expected` file.
fn run_fix_test(asm: PathBuf, expected: PathBuf, args: &[&str]) {
    let mut bin = rva_bin();
    let cmd = bin.arg("fix").arg(asm).args(args);
    let out = cmd.output().unwrap();
    let actual = String::from_utf8(out.stdout).unwrap();
    let expected = fs::read_to_string(in_tests_dir(expected)).unwrap();
    assert_eq!(actual, expected);
}

/// Run `rva fix` on `asm`, check that it refuses with `message` and leaves
/// the program unchanged.
fn run_fix_refusal_test(asm: PathBuf, message: &str) {
    let mut bin = rva_bin();
    let out = bin.arg("fix").arg(&asm).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(message), "{stderr}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout, fs::read_to_string(in_tests_dir(asm)).unwrap());
}

#[test]
fn no_args() {
    let mut cmd = rva_bin();
    cmd.assert().failure();
}

#[test]
fn missing_file_is_an_error_not_a_panic() {
    for command in ["lint", "fix"] {
        let out = rva_bin()
            .arg(command)
            .arg("no-such-file.s")
            .output()
            .unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.starts_with(&format!("rva {command}: unable to read no-such-file.s: ")),
            "{stderr}"
        );
        assert!(!stderr.contains("panicked"), "{stderr}");
    }
}

#[test]
fn sample() {
    let asm = PathBuf::from("./sample/unused-value.s");
    let out = PathBuf::from("./sample/unused-value.json");
    run_test(asm, out);
}

#[test]
fn use_before_assignment_in_entry_instruction() {
    // The function's first instruction reads t0, which nothing defined.
    let asm = PathBuf::from("./sample/use-before-assignment-entry.s");
    let out = PathBuf::from("./sample/use-before-assignment-entry.json");
    run_test(asm, out);
}

#[test]
fn spill_one_word_below_sp_is_clobbered_by_call() {
    // ra is spilled to -4(sp) without a frame; the callee may overwrite
    // that word, so the reload does not restore ra.
    let asm = PathBuf::from("./sample/spill-below-sp-call.s");
    let out = PathBuf::from("./sample/spill-below-sp-call.json");
    run_test(asm, out);
}

#[test]
fn function_before_print_ecall_is_marked_once() {
    // The print ecall in main does not exit, so its edge is promoted and
    // functions are marked again. That used to leave the old copy of `fn`
    // behind, giving a "Node in many functions" diagnostic and a duplicate
    // callee saved register diagnostic for each copy.
    let asm = PathBuf::from("./sample/function-before-print-ecall.s");
    let out = PathBuf::from("./sample/function-before-print-ecall.json");
    run_test(asm, out);
}

#[test]
fn return_through_copy_of_ra_checks_callee_saved_registers() {
    // `jr t0` with t0 = entry ra returns to the caller, so s0 must be restored.
    let asm = PathBuf::from("./sample/return-via-copy-of-ra-s0-not-restored.s");
    let out = PathBuf::from("./sample/return-via-copy-of-ra-s0-not-restored.json");
    run_test(asm, out);
}

#[test]
fn return_through_copy_of_ra_returns_value_to_caller() {
    // a0 set before `jr t0` is live in the caller, and no callee saved
    // register is modified.
    let asm = PathBuf::from("./sample/return-via-copy-of-ra.s");
    let out = PathBuf::from("./sample/return-via-copy-of-ra.json");
    run_test(asm, out);
}

#[test]
fn jump_through_register_to_address_is_not_return() {
    // `jr t0` with t0 = the address of a label is an indirect jump, not a return.
    let asm = PathBuf::from("./sample/jr-to-address-not-return.s");
    let out = PathBuf::from("./sample/jr-to-address-not-return.json");
    run_test(asm, out);
}

#[test]
fn plain_ret_checks_callee_saved_registers() {
    let asm = PathBuf::from("./sample/ret-s0-not-restored.s");
    let out = PathBuf::from("./sample/ret-s0-not-restored.json");
    run_test(asm, out);
}

#[test]
fn misaligned_sp_at_call_is_reported_without_panicking() {
    // sp is 18 bytes below its entry value at the call. The call's stack
    // clobber used to end at a misaligned offset and trip the alignment
    // assertion in the memory range map.
    let asm = PathBuf::from("./sample/misaligned-sp-at-call.s");
    let out = PathBuf::from("./sample/misaligned-sp-at-call.json");
    run_test(asm, out);
}

#[test]
fn byte_and_half_stores_at_unaligned_offsets() {
    // `sb` to 1(sp) and `sh` to 6(sp) are ordinary code, but used to panic.
    let asm = PathBuf::from("./sample/byte-store-odd-offset.s");
    let out = PathBuf::from("./sample/byte-store-odd-offset.json");
    run_test(asm, out);
}

#[test]
fn byte_store_over_saved_ra_invalidates_it() {
    let asm = PathBuf::from("./sample/byte-store-over-saved-ra.s");
    let out = PathBuf::from("./sample/byte-store-over-saved-ra.json");
    run_test(asm, out);
}

#[test]
fn metadata_directives_are_skipped() {
    let asm = PathBuf::from("./sample/metadata-directives.s");
    let out = PathBuf::from("./sample/metadata-directives.json");
    run_test(asm, out);
}

#[test]
fn section_directive_switches_segment_by_name() {
    let asm = PathBuf::from("./sample/section-directive.s");
    let out = PathBuf::from("./sample/section-directive.json");
    run_test(asm, out);
}

#[test]
fn float_instructions_affect_integer_registers() {
    let asm = PathBuf::from("./sample/float-instructions.s");
    let out = PathBuf::from("./sample/float-instructions.json");
    run_test(asm, out);
}

#[test]
fn undefined_calls_can_be_external() {
    // Without the flag, the call to puts_line is a "Labels not defined" error.
    let asm = PathBuf::from("./sample/undefined-call-external.s");
    let out = PathBuf::from("./sample/undefined-call-external.json");
    run_test_with_args(asm, out, &["--undefined-calls-are-external"]);
}

#[test]
fn callee_saved_restore_before_return_is_used() {
    let asm = PathBuf::from("./sample/callee-saved-restore-is-used.s");
    let out = PathBuf::from("./sample/callee-saved-restore-is-used.json");
    run_test(asm, out);
}

#[test]
fn address_taken_label_is_reachable() {
    let asm = PathBuf::from("./sample/address-taken-label.s");
    let out = PathBuf::from("./sample/address-taken-label.json");
    run_test(asm, out);
}

#[test]
fn indirect_call_clobbers_temporaries() {
    // jalr ra, 0(t0) calls an unknown function, so t1 may be overwritten
    // by the time it is read after the call.
    let asm = PathBuf::from("./sample/indirect-call.s");
    let out = PathBuf::from("./sample/indirect-call.json");
    run_test(asm, out);
}

#[test]
fn indirect_tail_call_reads_argument_registers() {
    // jr t0 jumps to an unknown target, which may read a0, so setting a0
    // before the jump is not an unused value.
    let asm = PathBuf::from("./sample/indirect-tail-call.s");
    let out = PathBuf::from("./sample/indirect-tail-call.json");
    run_test(asm, out);
}

// bad_func samples: good_func saves ra and s0 in its frame and calls
// bad_func, which breaks the calling convention on the a0 < 0 path.
// The expected output records what is reported today. Writes into the
// caller's frame (sw at 12(sp) with no frame of its own) are not reported
// yet, and the s0 clobber is reported only at the ret, without the write
// that caused it.

#[test]
fn bad_func_control() {
    // bad_func is just ret: only the harness diagnostics remain.
    let asm = PathBuf::from("./sample/bad-func-control.s");
    let out = PathBuf::from("./sample/bad-func-control.json");
    run_test(asm, out);
}

#[test]
fn bad_func_leaf_s0() {
    // s0 is overwritten on one path and not restored.
    let asm = PathBuf::from("./sample/bad-func-leaf-s0.s");
    let out = PathBuf::from("./sample/bad-func-leaf-s0.json");
    run_test(asm, out);
}

#[test]
fn bad_func_leaf_ra_slot() {
    // sw a0, 12(sp) overwrites the caller's saved ra on one path.
    let asm = PathBuf::from("./sample/bad-func-leaf-ra-slot.s");
    let out = PathBuf::from("./sample/bad-func-leaf-ra-slot.json");
    run_test(asm, out);
}

#[test]
fn bad_func_leaf_both() {
    // Both of the above on the same path.
    let asm = PathBuf::from("./sample/bad-func-leaf-both.s");
    let out = PathBuf::from("./sample/bad-func-leaf-both.json");
    run_test(asm, out);
}

#[test]
fn bad_func_recursive() {
    // Recursive version: saves ra into the caller's frame and uses s0
    // without saving it.
    let asm = PathBuf::from("./sample/bad-func-recursive.s");
    let out = PathBuf::from("./sample/bad-func-recursive.json");
    run_test(asm, out);
}

#[test]
fn stack_pointer_is_valid_at_program_entry() {
    // main allocates a frame and calls f: sp is valid at the call, and
    // reading sp in main is not a use before assignment.
    let asm = PathBuf::from("./sample/program-entry-sp.s");
    let out = PathBuf::from("./sample/program-entry-sp.json");
    run_test(asm, out);
}

#[test]
fn entry_annotation_marks_program_entry() {
    // f comes first in the file, but the program starts at main: without the
    // annotation, main would be unreachable.
    let asm = PathBuf::from("./sample/program-entry-annotation.s");
    let out = PathBuf::from("./sample/program-entry-annotation.json");
    run_test(asm, out);
}

#[test]
fn misplaced_and_repeated_entry_annotations_are_reported() {
    let asm = PathBuf::from("./sample/program-entry-annotation-errors.s");
    let out = PathBuf::from("./sample/program-entry-annotation-errors.json");
    run_test(asm, out);
}

#[test]
fn signature_annotations_drive_the_checks() {
    let asm = PathBuf::from("./sample/signature-annotation.s");
    let out = PathBuf::from("./sample/signature-annotation.json");
    run_test(asm, out);
}

#[test]
fn function_names_option_replaces_signature_annotation() {
    let asm = PathBuf::from("./sample/signature-annotation.s");
    let out = PathBuf::from("./sample/signature-annotation-overridden.json");
    run_test_with_args(asm, out, &["--function-names", "missing_arg:a0,a1:a0"]);
}

#[test]
fn unusable_signature_annotations_are_reported() {
    let asm = PathBuf::from("./sample/signature-annotation-errors.s");
    let out = PathBuf::from("./sample/signature-annotation-errors.json");
    run_test(asm, out);
}

#[test]
fn misaligned_sp_in_program_entry_is_reported() {
    // With sp known at the program entry, sp - 2 at the call is reported
    // as misaligned.
    let asm = PathBuf::from("./sample/program-entry-sp-misaligned.s");
    let out = PathBuf::from("./sample/program-entry-sp-misaligned.json");
    run_test(asm, out);
}

#[test]
fn store_into_caller_frame_is_reported() {
    // Stores at or above sp's value at the start of the function are
    // reported; stores inside the function's own frame are not.
    let asm = PathBuf::from("./sample/caller-frame-write.s");
    let out = PathBuf::from("./sample/caller-frame-write.json");
    run_test(asm, out);
}

#[test]
fn callee_saved_not_restored_levels() {
    // A callee-saved register that is not restored is reported as not
    // restored (every path), not restored on at least one path, or may not
    // be restored (a load or a call may have kept the original value).
    let asm = PathBuf::from("./sample/callee-saved-levels.s");
    let out = PathBuf::from("./sample/callee-saved-levels.json");
    run_test(asm, out);
}

#[test]
fn stack_alignment_defaults_to_4_bytes() {
    // An 8-byte frame is accepted by default.
    let asm = PathBuf::from("./sample/stack-alignment.s");
    let out = PathBuf::from("./sample/stack-alignment.json");
    run_test(asm, out);
}

#[test]
fn stack_alignment_can_be_set_to_16_bytes() {
    // With --stack-alignment 16, the call in the 8-byte frame is misaligned.
    let asm = PathBuf::from("./sample/stack-alignment.s");
    let out = PathBuf::from("./sample/stack-alignment-16.json");
    run_test_with_args(asm, out, &["--stack-alignment", "16"]);
}

#[test]
fn use_after_call_points_at_the_call() {
    // The error is at the read of t0; the call that may overwrite it is
    // attached as related information.
    let asm = PathBuf::from("./sample/use-after-call-related.s");
    let out = PathBuf::from("./sample/use-after-call-related.json");
    run_test(asm, out);
}

#[test]
fn use_after_call_reported_on_every_path() {
    // Both branches after the first call read t0, so both reads are
    // reported. The read after the second call belongs to that call only.
    let asm = PathBuf::from("./sample/use-after-call-paths.s");
    let out = PathBuf::from("./sample/use-after-call-paths.json");
    run_test(asm, out);
}

#[test]
fn use_after_call_to_external_function() {
    let asm = PathBuf::from("./sample/use-after-external-call.s");
    let out = PathBuf::from("./sample/use-after-external-call.json");
    run_test_with_args(asm, out, &["--undefined-calls-are-external"]);
}

#[test]
fn no_use_after_call_to_external_function_that_never_returns() {
    let asm = PathBuf::from("./sample/no-return-external-call.s");
    let out = PathBuf::from("./sample/no-return-external-call.json");
    run_test_with_args(asm, out, &["--undefined-calls-are-external"]);
}

#[test]
fn use_after_call_to_external_function_follows_its_signature() {
    let asm = PathBuf::from("./sample/use-after-external-call.s");
    let out = PathBuf::from("./sample/use-after-external-call.signature.json");
    run_test_with_args(asm, out, &["--function-names", "compute:a0,a2:a0"]);
}

#[test]
fn value_below_sp_read_after_call() {
    // A value stored below sp and read after a call is reported at the
    // read, with the store and the call attached. A store below sp that is
    // not read after a call gets a hint.
    let asm = PathBuf::from("./sample/stack-below-sp.s");
    let out = PathBuf::from("./sample/stack-below-sp.json");
    run_test(asm, out);
}

#[test]
fn not_restored_points_at_the_writes() {
    // The error is at the return; each write that overwrote s0 is attached
    // as related information.
    let asm = PathBuf::from("./sample/not-restored-origins.s");
    let out = PathBuf::from("./sample/not-restored-origins.json");
    run_test(asm, out);
}

#[test]
fn sp_not_restored_points_at_the_adjustment() {
    // When sp is not restored at a return, the instruction that moved it
    // is attached as related information.
    let asm = PathBuf::from("./sample/sp-not-restored-origins.s");
    let out = PathBuf::from("./sample/sp-not-restored-origins.json");
    run_test(asm, out);
}

#[test]
fn ra_saved_at_unaligned_offset_is_restored() {
    // ra is saved and reloaded at the same unaligned offset above sp,
    // across a call: it is restored, so only s0 is reported.
    let asm = PathBuf::from("./sample/unaligned-frame-restore.s");
    let out = PathBuf::from("./sample/unaligned-frame-restore.json");
    run_test(asm, out);
}

#[test]
fn unknown_store_clobbers_stack() {
    let asm = PathBuf::from("./sample/unknown-store-clobbers-stack.s");
    let out = PathBuf::from("./sample/unknown-store-clobbers-stack.json");
    run_test(asm, out);
}

#[test]
fn ablate_unknown_store_clobbers_stack() {
    // With the assumption off, the saved s0 survives the unknown store.
    let asm = PathBuf::from("./sample/unknown-store-clobbers-stack.s");
    let out = PathBuf::from("./sample/unknown-store-clobbers-stack.ablated.json");
    run_test_with_args(asm, out, &["--ablate", "unknown-store-clobbers-stack"]);
}

#[test]
fn ablate_call_clobbers_below_sp() {
    // With the assumption off, the spill below sp survives the call.
    let asm = PathBuf::from("./sample/spill-below-sp-call.s");
    let out = PathBuf::from("./sample/spill-below-sp-call.ablated.json");
    run_test_with_args(asm, out, &["--ablate", "call-clobbers-below-sp"]);
}

#[test]
fn ablate_indirect_call_is_call() {
    // With the assumption off, jalr ra is not a call, so t1 is not clobbered.
    let asm = PathBuf::from("./sample/indirect-call.s");
    let out = PathBuf::from("./sample/indirect-call.ablated.json");
    run_test_with_args(asm, out, &["--ablate", "indirect-call-is-call"]);
}

#[test]
fn ablate_indirect_jump_reads_arguments() {
    // With the assumption off, a0 set before `jr t0` is an unused value.
    let asm = PathBuf::from("./sample/indirect-tail-call.s");
    let out = PathBuf::from("./sample/indirect-tail-call.ablated.json");
    run_test_with_args(asm, out, &["--ablate", "indirect-jump-reads-arguments"]);
}

#[test]
fn timings_are_printed_as_json_on_stderr() {
    let mut bin = rva_bin();
    let output = bin
        .args(["lint", "--json", "--timings", "./sample/indirect-call.s"])
        .output()
        .unwrap();
    assert!(
        serde_json::from_slice::<TestCase>(&output.stdout).is_ok(),
        "stdout should still be the lint JSON"
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    let timings: serde_json::Value = serde_json::from_str(stderr.trim()).unwrap();
    for phase in [
        "parse",
        "cfg",
        "functions",
        "values",
        "liveness",
        "lints",
        "total",
    ] {
        assert!(
            timings["timings_us"][phase].is_u64(),
            "missing phase {phase}: {stderr}"
        );
    }
}

#[test]
fn fix_restores_before_every_return() {
    let asm = PathBuf::from("./sample/fix-multiple-returns.s");
    let fixed = PathBuf::from("./sample/fix-multiple-returns.fixed.s");
    run_fix_test(asm, fixed, &[]);
}

#[test]
fn fixed_multiple_returns_restore_callee_saved_registers() {
    let asm = PathBuf::from("./sample/fix-multiple-returns.fixed.s");
    let out = PathBuf::from("./sample/fix-multiple-returns.fixed.json");
    run_test(asm, out);
}

#[test]
fn fix_uses_aligned_frame_and_skips_functions_with_nothing_to_save() {
    let asm = PathBuf::from("./sample/fix-frame-size.s");
    let fixed = PathBuf::from("./sample/fix-frame-size.fixed.s");
    run_fix_test(asm, fixed, &[]);
}

#[test]
fn fixed_frame_size_sample_has_no_callee_saved_errors() {
    let asm = PathBuf::from("./sample/fix-frame-size.fixed.s");
    let out = PathBuf::from("./sample/fix-frame-size.fixed.json");
    run_test(asm, out);
}

#[test]
fn fix_goes_after_labels_on_the_same_line() {
    let asm = PathBuf::from("./sample/fix-label-same-line.s");
    let fixed = PathBuf::from("./sample/fix-label-same-line.fixed.s");
    run_fix_test(asm, fixed, &[]);
}

#[test]
fn fixed_label_same_line_sample_restores_on_every_path() {
    let asm = PathBuf::from("./sample/fix-label-same-line.fixed.s");
    let out = PathBuf::from("./sample/fix-label-same-line.fixed.json");
    run_test(asm, out);
}

#[test]
fn fix_moves_jumps_to_the_entry_after_the_saves() {
    let asm = PathBuf::from("./sample/fix-entry-loop.s");
    let fixed = PathBuf::from("./sample/fix-entry-loop.fixed.s");
    run_fix_test(asm, fixed, &[]);
}

#[test]
fn fixed_entry_loop_sample_restores_callee_saved_registers() {
    let asm = PathBuf::from("./sample/fix-entry-loop.fixed.s");
    let out = PathBuf::from("./sample/fix-entry-loop.fixed.json");
    run_test(asm, out);
}

#[test]
fn fix_refuses_when_sp_is_not_restored() {
    run_fix_refusal_test(
        PathBuf::from("./sample/fix-refuse-unbalanced-sp.s"),
        "not fixing grow: sp at the return on line 10 is not the same as at the entry",
    );
}

#[test]
fn fix_refuses_when_a_return_is_shared() {
    run_fix_refusal_test(
        PathBuf::from("./sample/fix-refuse-shared-return.s"),
        "not fixing outer: the return on line 15 is also part of another function",
    );
}

#[test]
fn fix_refuses_when_the_caller_frame_is_accessed() {
    run_fix_refusal_test(
        PathBuf::from("./sample/fix-refuse-stack-argument.s"),
        "not fixing first: line 12 accesses the stack at or above sp at the entry",
    );
}

fn fix_verify(asm: &str) -> (serde_json::Value, std::process::ExitStatus) {
    let output = rva_bin().args(["fix", "--verify", asm]).output().unwrap();
    (
        serde_json::from_slice(&output.stdout).unwrap(),
        output.status,
    )
}

#[test]
fn fix_verify_reports_the_fixed_diagnostic() {
    let (report, status) = fix_verify("./sample/fix-multiple-returns.s");
    assert!(status.success());
    assert_eq!(report["fixed_functions"], serde_json::json!(["pick"]));
    assert_eq!(report["totals"], serde_json::json!({"definite->none": 1}));
    let t = &report["transitions"][0];
    assert_eq!(t["family"], "callee-saved-register-not-restored");
    assert_eq!(t["function"], "pick");
    assert_eq!(t["subject"], "s1");
    assert_eq!(fix_temp_copies_of("fix-multiple-returns.s"), 0);
}

fn fix_temp_copies_of(name: &str) -> usize {
    fs::read_dir(in_tests_dir("sample"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(&format!(".{name}.rva-fix-"))
        })
        .count()
}

#[test]
fn fix_verify_lists_refused_functions() {
    let (report, status) = fix_verify("./sample/fix-refuse-unbalanced-sp.s");
    assert_eq!(status.code(), Some(1));
    assert_eq!(report["fixed_functions"], serde_json::json!([]));
    assert_eq!(report["refused"][0]["function"], "grow");
    assert!(report["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["kind"] == "unchanged"));
}

#[test]
fn fix_only_flagged_leaves_correct_functions_alone() {
    let output = rva_bin()
        .args([
            "fix",
            "--verify",
            "--only-flagged",
            "./sample/fix-multiple-returns.fixed.s",
        ])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["fixed_functions"], serde_json::json!([]));
}

#[test]
fn writes_to_zero_register_are_not_unused_values() {
    let asm = PathBuf::from("./sample/zero-register-writes.s");
    let out = PathBuf::from("./sample/zero-register-writes.json");
    run_test(asm, out);
}

#[test]
fn result_registers_default_to_a0_through_a7() {
    // a2 is a result by default, so reading it after the call is fine.
    let asm = PathBuf::from("./sample/result-registers.s");
    let out = PathBuf::from("./sample/result-registers.json");
    run_test(asm, out);
}

#[test]
fn result_registers_can_be_a0_and_a1() {
    // With --result-registers a0-a1, a2 is clobbered by the call.
    let asm = PathBuf::from("./sample/result-registers.s");
    let out = PathBuf::from("./sample/result-registers-a0-a1.json");
    run_test_with_args(asm, out, &["--result-registers", "a0-a1"]);
}

#[test]
fn csr_instructions_write_an_unknown_value_to_rd() {
    // Symbolic execution used to panic on any CSR instruction.
    let asm = PathBuf::from("./sample/csr-instructions.s");
    let out = PathBuf::from("./sample/csr-instructions.json");
    run_test(asm, out);
}

#[test]
fn stated_arguments_apply_to_defined_functions() {
    let asm = PathBuf::from("./sample/stated-arguments.s");
    let out = PathBuf::from("./sample/stated-arguments.json");
    let args = [
        "--function-names",
        "ignores_arg:a0,a1:",
        "missing_arg:a0:a0",
    ];
    run_test_with_args(asm, out, &args);
}

#[test]
fn stated_arguments_apply_to_the_first_function() {
    let asm = PathBuf::from("./sample/stated-arguments-first-function.s");
    let out = PathBuf::from("./sample/stated-arguments-first-function.json");
    run_test_with_args(asm, out, &["--function-names", "sum:a0:a0"]);
}
