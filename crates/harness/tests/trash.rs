//! Moves a throwaway project to the Trash (run on purpose: `cargo test --test trash -- --ignored`).
#[test]
#[ignore]
fn a_project_goes_to_the_trash() {
    let dir = std::env::temp_dir().join(format!("tellushive-trash-test-{}", std::process::id()));
    let p = th_harness::Project::create(&dir, th_harness::ProjectInfo { name: "trash test".into(), ..Default::default() }).unwrap();
    assert!(th_harness::Project::trash(&std::env::temp_dir()).is_err(), "a folder without project.json is refused");
    th_harness::Project::trash(&p.dir).unwrap();
    assert!(!p.dir.exists());
}
