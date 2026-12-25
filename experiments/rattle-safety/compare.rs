// Compares safety.rs with decisions.txt. Append this file to code-rs/core/src/safety.rs, then run:
//   cargo test --profile dev-fast -p code-core --lib matches_rattle

#[cfg(test)]
mod rattle_table {
    use super::*;
    use crate::protocol::RejectConfig;

    fn name(check: SafetyCheck) -> &'static str {
        match check {
            SafetyCheck::AutoApprove { sandbox_type: SandboxType::None, .. } => "run-unsandboxed",
            SafetyCheck::AutoApprove { .. } => "run-sandboxed",
            SafetyCheck::AskUser => "ask",
            SafetyCheck::Reject { .. } => "reject",
        }
    }

    fn empty_patch(cwd: &Path) -> ApplyPatchAction {
        let argv = ["apply_patch", "*** Begin Patch\n*** End Patch"].map(String::from);
        match code_apply_patch::maybe_parse_apply_patch_verified(&argv, cwd) {
            code_apply_patch::MaybeApplyPatchVerified::Body(action) => action,
            _ => panic!("an empty patch should parse"),
        }
    }

    /// Every policy, with each `Reject` setting that the decisions read.
    fn policies() -> Vec<(u8, AskForApproval)> {
        let mut all = vec![
            (0, AskForApproval::UnlessTrusted),
            (1, AskForApproval::OnFailure),
            (2, AskForApproval::OnRequest),
            (5, AskForApproval::Never),
        ];
        for bits in 0..32u8 {
            let bit = |n: u8| bits >> n & 1 == 1;
            let config = RejectConfig {
                sandbox_approval: bit(0),
                rules: bit(1),
                skill_approval: bit(2),
                request_permissions: bit(3),
                mcp_elicitations: bit(4),
            };
            all.push((if bit(0) || bit(1) { 3 } else { 4 }, AskForApproval::Reject(config)));
        }
        all
    }

    /// This platform's half of the table: the other half is for one without a sandbox.
    #[test]
    fn matches_rattle() {
        let tmp = tempfile::TempDir::new().unwrap();
        let cwd = tmp.path().join("project");
        let sandboxes = [
            SandboxPolicy::ReadOnly,
            SandboxPolicy::WorkspaceWrite {
                writable_roots: vec![],
                network_access: false,
                exclude_tmpdir_env_var: true,
                exclude_slash_tmp: true,
                allow_git_writes: true,
            },
            SandboxPolicy::DangerFullAccess,
        ];
        let can = u8::from(get_platform_sandbox().is_some());
        let table: HashSet<&str> = include_str!("../../../experiments/rattle-safety/decisions.txt").lines().collect();
        let mut seen = HashSet::new();
        let mut check = |line: String| {
            assert!(table.contains(line.as_str()), "Rattle decides differently: {line}");
            seen.insert(line);
        };
        for (p, policy) in policies() {
            for (s, sandbox) in sandboxes.iter().enumerate() {
                for a in 0..2u8 {
                    let command = assess_safety_for_untrusted_command(policy, sandbox, a == 1);
                    check(format!("command {p} {s} escalated={a} sandbox={can} {}", name(command)));
                    let path = if a == 1 { cwd.join("in.txt") } else { tmp.path().join("out.txt") };
                    let full = ApplyPatchAction::new_add_for_test(&path, String::new());
                    let none = empty_patch(&cwd);
                    for (empty, action) in [(0, &full), (1, &none)] {
                        let patch = assess_patch_safety(action, policy, sandbox, &cwd);
                        check(format!("patch {p} {s} empty={empty} inside={a} sandbox={can} {}", name(patch)));
                    }
                }
            }
        }
        assert_eq!(seen.len(), table.len() / 2);
    }
}
