//! Unit tests for `src/agents/skills.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use crate::panes::term::Kind;

/// A fresh HOME (with Claude Code's folder in it) and project, under the temp folder.
fn dirs(name: &str) -> (Dirs, PathBuf) {
    let top = crate::test_support::dir(&format!("skills-{name}"));
    let home = top.join("home");
    let dirs = Dirs {
        claude: home.join(".claude"),
        home,
        root: top.join("project"),
    };
    fs::create_dir_all(&dirs.claude).unwrap();
    fs::create_dir_all(&dirs.root).unwrap();
    (dirs, top)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn skill(folder: &Path, name: &str, description: &str) {
    write(
        &folder.join(name).join("SKILL.md"),
        &format!("---\nname: {name}\ndescription: {description}\n---\n\n# {name}\n"),
    );
}

fn spec(program: &str) -> &'static Spec {
    spec_of(program).unwrap()
}

/// Each skill's name and whether it's on.
fn states(skills: &[Skill]) -> Vec<(&str, bool)> {
    (skills.iter())
        .map(|skill| (skill.name.as_str(), skill.on))
        .collect()
}

#[test]
fn reads_names_and_descriptions_in_the_shapes_skills_write_them() {
    let folded = "---\nname: alpha\ndescription: >\n  Forces the laziest\n  solution.\nlicense: MIT\n---\nbody";
    assert_eq!(
        frontmatter(folded),
        (Some("alpha".into()), "Forces the laziest solution.".into())
    );
    let quoted = "---\nname: 'beta'\ndescription: \"Use when \\\"asked\\\"\"\n---\n";
    assert_eq!(
        frontmatter(quoted),
        (Some("beta".into()), "Use when \"asked\"".into())
    );
    assert_eq!(frontmatter("# no frontmatter\n"), (None, String::new()));
}

#[test]
fn finds_each_agents_skills_and_which_are_off() {
    let (dirs, top) = dirs("find");
    let user = dirs.claude.join("skills");
    skill(&user, "alpha", "the user's");
    skill(&dirs.root.join(".claude/skills"), "alpha", "the project's");
    skill(&user.join(".trash"), "gone", "hidden folders are skipped");
    // A plugin that's on, one that's off, and claude.ai's synced skills.
    let plugins = top.join("plugins");
    skill(&plugins.join("on/skills"), "tool", "a plugin's");
    skill(&plugins.join("off/skills"), "nope", "a plugin that's off");
    let installed = json!({"version": 2, "plugins": {
        "on@market": [{"scope": "user", "installPath": plugins.join("on")}],
        "off@market": [{"scope": "user", "installPath": plugins.join("off")}],
    }});
    write(
        &dirs.claude.join("plugins/installed_plugins.json"),
        &installed.to_string(),
    );
    write(
        &dirs.claude.join("settings.json"),
        r#"{"enabledPlugins": {"on@market": true, "off@market": false},
            "skillOverrides": {"on:tool": "off", "alpha": "off", "docx": "name-only"}}"#,
    );
    write(
        &user.join("synced/bucket/manifest.json"),
        r#"{"skills": [{"name": "docx", "description": "Word files"}]}"#,
    );
    let synced = dirs.claude.join("plugins/synced/bucket");
    skill(&synced.join("rules/skills"), "rules", "a synced plugin's");
    skill(&synced.join("rules~g2/skills"), "rules", "another copy");
    let claude = list(spec("claude"), &dirs);
    assert_eq!(
        states(&claude),
        [
            ("alpha", false),
            ("docx", true),
            ("on:tool", true),
            ("rules:rules", true)
        ]
    );
    assert_eq!(claude[0].description, "the project's", "the project's wins");
    let locked: Vec<bool> = claude.iter().map(|skill| skill.locked).collect();
    assert_eq!(
        locked,
        [false, false, true, true],
        "a plugin's skills go with it"
    );

    // Codex: its own bundled skills, the shared folder, and a path entry that turns one off.
    skill(
        &dirs.home.join(".codex/skills/.system"),
        "imagegen",
        "bundled",
    );
    let shared = dirs.home.join(".agents/skills");
    skill(&shared, "solana", "shared");
    let path = shared.join("solana/SKILL.md");
    let config =
        format!("[tui]\nx = true\n\n[[skills.config]]\npath = {path:?}\nenabled = false\n");
    write(&dirs.home.join(".codex/config.toml"), &config);
    let codex = list(spec("codex"), &dirs);
    assert_eq!(states(&codex), [("imagegen", true), ("solana", false)]);

    let programs = |open: &[&str]| -> Vec<&str> {
        (agents(&dirs, open).iter())
            .map(|spec| spec.program)
            .collect()
    };
    assert_eq!(
        programs(&[]),
        ["claude", "codex"],
        "only the agents the user has"
    );
    assert_eq!(
        programs(&["goose"]),
        ["claude", "codex", "goose"],
        "and those in a tab"
    );
}

#[test]
fn turns_a_skill_off_and_on_in_each_agents_own_config() {
    let (dirs, _) = dirs("switch");
    let round_trip = |program: &str, file: &Path, original: &str, check: &dyn Fn(&str)| {
        write(file, original);
        set(spec(program), &dirs, "x", false).unwrap();
        let changed = fs::read_to_string(file).unwrap();
        check(&changed);
        set(spec(program), &dirs, "x", true).unwrap();
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            original,
            "{program} as it was"
        );
    };
    round_trip(
        "claude",
        &dirs.claude.join("settings.json"),
        "{\n  \"model\": \"opus\",\n  \"theme\": \"dark\"\n}\n",
        &|text| {
            let model = text.find("model").unwrap();
            assert!(
                text.find("theme").unwrap() > model,
                "keeps the order: {text}"
            );
            assert!(
                text.contains("\"skillOverrides\": {\n    \"x\": \"off\""),
                "{text}"
            );
        },
    );
    round_trip(
        "codex",
        &dirs.home.join(".codex/config.toml"),
        "[tui]\nscreen_reader_detection_done = true\n",
        &|text| assert!(codex_off(text).contains("x"), "{text}"),
    );
    round_trip(
        "qwen",
        &dirs.home.join(".qwen/settings.json"),
        "{\n  \"skills\": {\n    \"disabled\": [\n      \"a\"\n    ]\n  }\n}\n",
        &|text| assert!(text.contains("\"a\",\n      \"x\""), "{text}"),
    );
    round_trip(
        "opencode",
        &dirs.home.join(".config/opencode/opencode.jsonc"),
        "{\n  \"$schema\": \"https://opencode.ai/config.json\"\n}",
        &|text| {
            let config: Value = serde_json::from_str(text).unwrap();
            let rule = json!({"action": "skill", "resource": "x", "effect": "deny"});
            assert_eq!(config["permissions"], json!([rule]));
        },
    );
    // A switch that turns a skill back on that Codex's own menu turned off.
    let path = "/somewhere/x/SKILL.md";
    let codex = format!("[[skills.config]]\npath = \"{path}\"\nenabled = false\n");
    assert!(codex_off(&codex).contains("x"));
    assert!(!codex_off(&codex_set(&codex, "x", true)).contains("x"));

    let copilot = dirs.home.join(".copilot/settings.json");
    set(spec("copilot"), &dirs, "x", false).unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&copilot).unwrap()).unwrap();
    assert_eq!(saved, json!({"disabledSkills": ["x"]}), "made when missing");

    let commented = "{\n  // mine\n  \"skillOverrides\": {}\n}\n";
    write(&dirs.claude.join("settings.json"), commented);
    assert!(set(spec("claude"), &dirs, "x", false).is_err());
    let after = fs::read_to_string(dirs.claude.join("settings.json")).unwrap();
    assert_eq!(after, commented, "a file it can't read is left alone");
    assert!(
        set(spec("cursor-agent"), &dirs, "x", false).is_err(),
        "no switch"
    );
}

#[test]
fn reads_the_skills_a_conversation_called() {
    let (dirs, _) = dirs("used");
    let transcript = dirs.root.join("chat.jsonl");
    let lines = [
        r#"{"type":"user","message":{"content":"<command-name>/ponytail:ponytail</command-name>"}}"#,
        r#"{"message":{"content":[{"type":"tool_use","id":"t","name":"Skill","input":{"skill":"solana-dev"}}]}}"#,
        r#"{"type":"user","message":{"content":"no skill here"}}"#,
    ];
    write(&transcript, &lines.join("\n"));
    let used = used(&transcript);
    assert_eq!(used.len(), 2, "{used:?}");
    assert!(named(&used, "ponytail:ponytail") && named(&used, "x:solana-dev"));
    assert!(!named(&used, "simplify"));
}

#[test]
fn every_skills_agent_runs_in_a_tab() {
    for spec in &SPECS {
        assert!(
            Kind::all().any(|kind| kind.name() == spec.program),
            "{}",
            spec.program
        );
    }
}

#[test]
fn lists_the_tabs_then_the_active_tabs_agent_first() {
    let tab = |number, kind, active| Running {
        number,
        title: format!("{number} {}", Kind::name(kind)),
        kind,
        session: None,
        active,
    };
    let codex = Kind::Agent(&crate::agents::claude::AGENTS[0]);
    let tabs = [
        tab(1, Kind::Shell, false),
        tab(2, Kind::Claude, false),
        tab(3, codex, true),
    ];
    let skill = |name: &str, on| Skill {
        name: name.to_owned(),
        description: "does things".to_owned(),
        on,
        locked: false,
    };
    let mut view = View {
        agents: vec![
            (spec("claude"), vec![skill("ponytail:ponytail", true)]),
            (spec("codex"), vec![skill("solana", false)]),
            (spec("cursor-agent"), vec![skill("ponytail:ponytail", true)]),
        ],
        used: ["ponytail".to_owned()].into(),
        ..View::default()
    };
    let items = view.rebuild(&tabs);
    assert_eq!(
        items,
        [
            "Tab 2 claude · Claude Code",
            "Tab 3 codex · Codex",
            "Codex: 1 skill, 1 off",
            "$solana             does things",
            "Claude Code: 1 skill",
            "/ponytail:ponytail  Claude Code · used · does things",
            "Cursor CLI: 1 skill",
            "/ponytail:ponytail  Cursor CLI · does things",
        ]
    );
    let marks: Vec<_> = (0..items.len()).map(|index| view.mark(index)).collect();
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(marks, [no, yes, None, no, None, yes, None, yes]);
    assert_eq!(
        view.rows[1],
        Row::Tab {
            number: 3,
            active: true
        }
    );
}

fn skill_row(name: &str, on: bool) -> Skill {
    Skill {
        name: name.to_owned(),
        description: "does things".to_owned(),
        on,
        locked: false,
    }
}

#[test]
fn front_matter_takes_its_own_top_level_keys_only() {
    let read = |text: &str| frontmatter(text);
    let named = |name: &str, description: &str| (Some(name.to_owned()), description.to_owned());
    assert_eq!(
        read("--- \nname: a\ndescription: b\n---\nname: body\n"),
        named("a", "b"),
        "a fence may end in spaces, and the body isn't read"
    );
    assert_eq!(
        read("---\r\nname: a\r\ndescription: b\r\n---\r\n"),
        named("a", "b"),
        "Windows line ends"
    );
    assert_eq!(
        read("---\nname: a\ndescription: b\n"),
        named("a", "b"),
        "an unclosed block is read to the end"
    );
    assert_eq!(
        read("---\nmeta:\n  name: inner\nnames: x\ndescription: b\n---\n"),
        (None, "b".to_owned()),
        "a nested name or another key isn't the skill's name"
    );
    for empty in ["name:", "name:   ", "name: ''", "name: \"\""] {
        assert_eq!(
            read(&format!("---\n{empty}\ndescription: b\n---\n")).0,
            None,
            "{empty:?} is no name, so the folder's is used"
        );
    }
    assert_eq!(
        read("---\nname: a\n---\n"),
        named("a", ""),
        "no description"
    );
    assert_eq!(read(""), (None, String::new()));
}

#[test]
fn block_descriptions_join_their_indented_lines() {
    let literal = "---\ndescription: |\n  line one\n\n\tline two\nname: z\n---\n";
    assert_eq!(
        frontmatter(literal),
        (Some("z".into()), "line one line two".into()),
        "blank lines are skipped, tabs indent too, and the block ends at the next key"
    );
    let stripped = "---\nname: z\ndescription: >-\n  folded\n  text\n---\n";
    assert_eq!(frontmatter(stripped).1, "folded text", ">- is a block too");
    let empty = "---\nname: z\ndescription: >\nlicense: MIT\n---\n";
    assert_eq!(frontmatter(empty).1, "", "a block with no lines");
}

#[test]
fn quotes_come_off_with_their_escapes() {
    assert_eq!(unquote(" \"say \\\"hi\\\"\" "), "say \"hi\"");
    assert_eq!(unquote("'it''s'"), "it's");
    assert_eq!(unquote("plain words"), "plain words");
    assert_eq!(unquote("\"\""), "");
    assert_eq!(unquote("\""), "\"", "one quote alone stays");
    assert_eq!(
        unquote("\"mixed'"),
        "\"mixed'",
        "quotes that don't match stay"
    );
}

#[test]
fn a_skill_folder_needs_a_skill_md_and_may_rename_itself() {
    let (dirs, _) = dirs("scan");
    let folder = dirs.root.join("skills");
    write(&folder.join("empty/README.md"), "no SKILL.md here");
    write(&folder.join("bare/SKILL.md"), "# no front matter\n");
    write(
        &folder.join("folder-name/SKILL.md"),
        "---\nname: own-name\ndescription: renamed\n---\n",
    );
    write(&folder.join("loose.md"), "a file, not a folder");
    let mut found = Vec::new();
    scan(&folder, "", &mut found);
    scan(&folder, "", &mut found);
    let got: Vec<_> = (found.iter())
        .map(|s| (s.name.as_str(), s.description.as_str(), s.locked))
        .collect();
    assert_eq!(
        got,
        [("bare", "", false), ("own-name", "renamed", false)],
        "by the folder's name when the file has none, and once however often it's found"
    );
    let mut plugin = Vec::new();
    scan(&folder, "tools:", &mut plugin);
    assert_eq!(
        (plugin[0].name.as_str(), plugin[0].locked),
        ("tools:bare", true),
        "a plugin's are prefixed and locked"
    );
    scan(&folder.join("missing"), "", &mut plugin);
    assert_eq!(plugin.len(), 2, "a missing folder adds nothing");
}

#[test]
fn a_name_matches_with_or_without_its_plugin() {
    let names: HashSet<String> = ["solana".to_owned(), "p:docs".to_owned()].into();
    assert!(named(&names, "solana"));
    assert!(named(&names, "x:solana"), "the part after the plugin");
    assert!(named(&names, "p:docs"));
    assert!(!named(&names, "docs"), "a plugin's name needs its prefix");
    assert!(!named(&names, "x:other"));
    assert!(!named(&HashSet::new(), "solana"));
}

#[test]
fn claude_code_s_folder_stands_in_for_claude_only_in_its_own_rows() {
    let dirs = Dirs {
        home: PathBuf::from("/h"),
        claude: PathBuf::from("/c"),
        root: PathBuf::from("/r"),
    };
    assert_eq!(
        dirs.home(spec("claude"), ".claude/skills"),
        Path::new("/c/skills")
    );
    assert_eq!(
        dirs.home(spec("opencode"), ".claude/skills"),
        Path::new("/h/.claude/skills"),
        "other agents read the folder in HOME"
    );
    assert_eq!(
        dirs.home(spec("codex"), ".agents/skills"),
        Path::new("/h/.agents/skills")
    );
    assert!(spec_of("aider").is_none(), "Aider reads no skills");
    assert_eq!(spec("claude").label, "Claude Code");
}

#[test]
fn every_agents_call_and_switch_file_make_sense() {
    let mut programs = HashSet::new();
    for spec in &SPECS {
        assert!(programs.insert(spec.program), "{} twice", spec.program);
        assert!(
            spec.call.is_empty() || spec.call.matches("{}").count() == 1,
            "{}: a call names the skill once",
            spec.program
        );
        if let Switch::List(file, path) = spec.switch {
            assert!(
                file.starts_with(&format!("{}/", spec.config)),
                "{}: its switch is in its own folder",
                spec.program
            );
            assert!(!path.is_empty(), "{}", spec.program);
        }
    }
}

#[test]
fn each_agent_reads_its_own_folders_with_the_projects_first() {
    let (dirs, _) = dirs("folders");
    skill(&dirs.root.join(".github/skills"), "review", "the project's");
    skill(&dirs.home.join(".copilot/skills"), "review", "the user's");
    skill(&dirs.home.join(".agents/skills"), "shared", "everyone's");
    skill(
        &dirs.root.join(".cursor/skills"),
        "cursor-only",
        "not Copilot's",
    );
    let copilot = list(spec("copilot"), &dirs);
    let got: Vec<_> = (copilot.iter())
        .map(|s| (s.name.as_str(), s.description.as_str()))
        .collect();
    assert_eq!(got, [("review", "the project's"), ("shared", "everyone's")]);
    let names = |program| -> Vec<String> {
        (list(spec(program), &dirs).into_iter())
            .map(|s| s.name)
            .collect()
    };
    assert_eq!(names("cursor-agent"), ["cursor-only", "shared"]);
    assert_eq!(names("droid"), ["shared"]);
    assert!(
        names("claude").is_empty(),
        "Claude Code doesn't read .agents"
    );
}

#[test]
fn claude_plugins_count_where_they_are_on_and_installed_for_this_project() {
    let (dirs, top) = dirs("plugins");
    let plugins = top.join("plugins");
    for plugin in ["mine", "here", "there", "local-off"] {
        skill(&plugins.join(plugin).join("skills"), "s", plugin);
    }
    let installed = json!({"plugins": {
        "mine@m": [{"scope": "user", "installPath": plugins.join("mine")}],
        "here@m": [{"scope": "project", "projectPath": dirs.root, "installPath": plugins.join("here")}],
        "there@m": [{"scope": "project", "projectPath": "/elsewhere", "installPath": plugins.join("there")}],
        "local-off@m": [{"scope": "user", "installPath": plugins.join("local-off")}],
        "no-path@m": [{"scope": "user"}],
    }});
    write(
        &dirs.claude.join("plugins/installed_plugins.json"),
        &installed.to_string(),
    );
    let all_on = json!({"enabledPlugins": {
        "mine@m": true, "here@m": true, "there@m": true, "local-off@m": true, "no-path@m": true,
    }});
    write(&dirs.claude.join("settings.json"), &all_on.to_string());
    write(
        &dirs.root.join(".claude/settings.local.json"),
        r#"{"enabledPlugins": {"local-off@m": false}}"#,
    );
    let names: Vec<String> = (list(spec("claude"), &dirs).into_iter())
        .map(|s| s.name)
        .collect();
    assert_eq!(
        names,
        ["here:s", "mine:s"],
        "another project's install, one the local settings turn off, and one with no path are left out"
    );
}

#[test]
fn only_the_newest_synced_account_counts() {
    let (dirs, _) = dirs("synced");
    let synced = dirs.claude.join("skills/synced");
    write(
        &synced.join("old/manifest.json"),
        r#"{"skills": [{"name": "stale", "description": "an old account's"}]}"#,
    );
    let old = fs::File::options()
        .write(true)
        .open(synced.join("old/manifest.json"))
        .unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(9))
        .unwrap();
    write(
        &synced.join("new/manifest.json"),
        r#"{"skills": [{"name": "pdf"}, {"description": "no name"}, {"name": 3}]}"#,
    );
    let plugins = dirs.claude.join("plugins/synced");
    skill(
        &plugins.join("new/sheets/skills"),
        "xlsx",
        "a synced plugin's",
    );
    skill(&plugins.join("new/.cache/skills"), "hidden", "skipped");
    skill(
        &plugins.join("old/legacy/skills"),
        "legacy",
        "the old account's",
    );
    write(&plugins.join("new/notes.txt"), "not a plugin");
    let claude = list(spec("claude"), &dirs);
    let got: Vec<_> = (claude.iter())
        .map(|s| (s.name.as_str(), s.description.as_str(), s.locked))
        .collect();
    assert_eq!(
        got,
        [
            ("pdf", "", false),
            ("sheets:xlsx", "a synced plugin's", true)
        ],
        "a synced skill without a name is skipped"
    );
}

#[test]
fn each_switch_reads_only_what_turns_a_skill_off() {
    let (dirs, _) = dirs("off");
    let off_of = |program: &str| -> Vec<String> {
        let mut names: Vec<String> = off(spec(program), &dirs).into_iter().collect();
        names.sort();
        names
    };
    write(
        &dirs.claude.join("settings.json"),
        r#"{"skillOverrides": {"a": "off", "b": "on", "c": "name-only", "d": false}}"#,
    );
    assert_eq!(off_of("claude"), ["a"], "only \"off\" is off");
    write(
        &dirs.home.join(".copilot/settings.json"),
        r#"{"disabledSkills": ["a", 3, null, "b"]}"#,
    );
    assert_eq!(off_of("copilot"), ["a", "b"], "only names count");
    write(
        &dirs.home.join(".qwen/settings.json"),
        r#"{"skills": {"disabled": "a"}}"#,
    );
    assert!(off_of("qwen").is_empty(), "a name that isn't in a list");
    write(
        &dirs.home.join(".config/opencode/opencode.json"),
        &json!({
            "permission": {"skill": {"old": "deny", "kept": "allow"}},
            "permissions": [
                {"action": "skill", "resource": "a", "effect": "deny"},
                {"action": "bash", "resource": "b", "effect": "deny"},
                {"action": "skill", "effect": "deny"},
                {"action": "skill", "resource": "old", "effect": "allow"},
                {"action": "skill", "resource": "c", "effect": "deny"},
            ],
        })
        .to_string(),
    );
    assert_eq!(
        off_of("opencode"),
        ["a", "c"],
        "a later rule allows a skill the older shape denied"
    );
    write(&dirs.home.join(".factory/settings.json"), "{ not json");
    assert!(
        off_of("droid").is_empty(),
        "a file it can't read turns nothing off"
    );
    assert!(off_of("goose").is_empty(), "no switch, nothing off");
}

#[test]
fn opencode_s_json_file_wins_over_its_jsonc() {
    let (dirs, _) = dirs("opencode-file");
    let folder = dirs.home.join(".config/opencode");
    assert_eq!(
        switch_file(spec("opencode"), &dirs),
        Some(folder.join("opencode.json")),
        "the one to make when there's none"
    );
    write(&folder.join("opencode.jsonc"), "{}");
    assert_eq!(
        switch_file(spec("opencode"), &dirs),
        Some(folder.join("opencode.jsonc"))
    );
    write(&folder.join("opencode.json"), "{}");
    assert_eq!(
        switch_file(spec("opencode"), &dirs),
        Some(folder.join("opencode.json"))
    );
    assert_eq!(
        switch_file(spec("claude"), &dirs),
        Some(dirs.claude.join("settings.json"))
    );
    assert_eq!(switch_file(spec("amp"), &dirs), None);
}

#[test]
fn switching_writes_only_what_it_must() {
    let (dirs, _) = dirs("set-json");
    let settings = dirs.claude.join("settings.json");
    set(spec("claude"), &dirs, "x", false).unwrap();
    set(spec("claude"), &dirs, "x", false).unwrap();
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "{\n  \"skillOverrides\": {\n    \"x\": \"off\"\n  }\n}\n",
        "made when missing, and off twice is off once"
    );
    set(spec("claude"), &dirs, "x", true).unwrap();
    assert_eq!(fs::read_to_string(&settings).unwrap(), "{}\n");

    let copilot = dirs.home.join(".copilot/settings.json");
    write(&copilot, "  \n");
    set(spec("copilot"), &dirs, "x", false).unwrap();
    set(spec("copilot"), &dirs, "x", false).unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&copilot).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({"disabledSkills": ["x"]}),
        "a blank file is an empty one"
    );

    let opencode = dirs.home.join(".config/opencode/opencode.json");
    write(
        &opencode,
        r#"{"permission": {"skill": {"x": "deny", "y": "deny"}}}"#,
    );
    set(spec("opencode"), &dirs, "x", true).unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&opencode).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({"permission": {"skill": {"y": "deny"}}}),
        "turning one on takes it out of the older shape, adding no rules"
    );
}

#[test]
fn a_config_of_the_wrong_shape_is_left_alone() {
    let (dirs, _) = dirs("set-shape");
    let qwen = dirs.home.join(".qwen/settings.json");
    write(&qwen, "{\"skills\": 3}\n");
    assert_eq!(
        set(spec("qwen"), &dirs, "x", false),
        Err(format!("{}: skills isn't an object", qwen.display()))
    );
    let claude = dirs.claude.join("settings.json");
    write(&claude, "{\"skillOverrides\": []}\n");
    assert_eq!(
        set(spec("claude"), &dirs, "x", false),
        Err(format!(
            "{}: skillOverrides isn't what it should be",
            claude.display()
        ))
    );
    write(&claude, "[]\n");
    assert!(
        set(spec("claude"), &dirs, "x", false).is_err(),
        "not an object at all"
    );
    assert_eq!(fs::read_to_string(&qwen).unwrap(), "{\"skills\": 3}\n");
    assert_eq!(fs::read_to_string(&claude).unwrap(), "[]\n");
}

#[test]
fn codex_entries_apply_in_order_and_only_in_their_own_table() {
    let text = "\
[[skills.config]]
name = \"a\"
enabled = false

[[skills.config]]
name = \"a\"
enabled = true

[[skills.config]]
name = \"b\" # a comment
enabled = false # off for now

[[skills.config]]
enabled = false

[other]
name = \"c\"
enabled = false

  [[skills.config]]
  path = \"/x/d/SKILL.md\"
  enabled = false
";
    let mut off: Vec<String> = codex_off(text).into_iter().collect();
    off.sort();
    assert_eq!(
        off,
        ["b", "d"],
        "the last entry for a wins, comments are dropped, an entry without a name and \
         other tables count for nothing"
    );
}

#[test]
fn codex_switches_add_one_entry_and_take_back_their_own() {
    let added = codex_set("[tui]\nx = 1", "s", false);
    assert_eq!(
        added, "[tui]\nx = 1\n\n[[skills.config]]\nname = \"s\"\nenabled = false\n",
        "the file gets its last line break first"
    );
    assert_eq!(
        codex_set(&added, "s", false),
        added,
        "off twice adds nothing"
    );
    assert_eq!(
        codex_set(&added, "s", true),
        "[tui]\nx = 1\n",
        "on takes it back"
    );
    assert_eq!(
        codex_set("", "s", true),
        "",
        "a skill that's on stays as it is"
    );
}

#[test]
fn every_skill_call_in_a_transcript_counts_once() {
    let (dirs, _) = dirs("used-more");
    let transcript = dirs.root.join("chat.jsonl");
    let mut bytes = Vec::new();
    bytes.extend(br#"{"a":{"name":"Skill","input":{"skill":"one"}},"b":{"name":"Skill","input":{"skill":"two"}}}"#);
    bytes.extend(b"\n<command-name>/</command-name> \xff <command-name>/three</command-name>\n");
    bytes.extend(br#"{"name":"Skill","input":{"skill":"one"}}"#);
    fs::write(&transcript, bytes).unwrap();
    assert_eq!(
        used(&transcript),
        HashSet::from(["one", "two", "three"].map(str::to_owned)),
        "several on a line, past bytes that aren't text, and no empty name"
    );
    assert!(used(&dirs.root.join("missing.jsonl")).is_empty());
}

#[test]
fn headers_count_skills_and_calls_take_each_agents_syntax() {
    let mut view = View {
        agents: vec![
            (spec("goose"), vec![skill_row("a", true)]),
            (spec("amp"), vec![skill_row("b", true)]),
            (
                spec("crush"),
                vec![
                    skill_row("c", false),
                    skill_row("d", false),
                    skill_row("e", true),
                ],
            ),
            (spec("qwen"), vec![]),
        ],
        used: ["a".to_owned()].into(),
        ..View::default()
    };
    let items = view.rebuild(&[]);
    // Calls are padded to the widest, "Use the b skill".
    let row = |call: &str| format!("{call:<15}  does things");
    assert_eq!(
        items,
        [
            "Goose: 1 skill".to_owned(),
            row("/skills a"),
            "Amp: 1 skill".to_owned(),
            row("Use the b skill"),
            "Crush: 3 skills, 2 off".to_owned(),
            row("c"),
            row("d"),
            row("e"),
            "Qwen Code: no skills".to_owned(),
        ],
        "with no tab, in the order given; used only marks Claude's"
    );
    assert_eq!(
        view.rebuild(&[]).len(),
        items.len(),
        "rebuilding starts over"
    );
    assert_eq!(view.rows.len(), items.len());
    assert_eq!(view.mark(5), Some(false));
    assert_eq!(view.mark(items.len()), None, "past the last row");
}

#[test]
fn long_rows_are_cut_to_fit_by_the_button() {
    let long = "n".repeat(40);
    let mut view = View {
        agents: vec![(
            spec("crush"),
            vec![skill_row(&long, true), skill_row("short", true)],
        )],
        ..View::default()
    };
    view.agents[0].1[1].description = "d".repeat(80);
    let items = view.rebuild(&[]);
    assert_eq!(
        items[1],
        format!("{long}  does things"),
        "a long name isn't padded past it"
    );
    let short = &items[2];
    assert!(
        short.starts_with(&format!("short{}  ddd", " ".repeat(25))),
        "{short}"
    );
    assert_eq!(short.width(), ROW_WIDTH, "{short}");
    assert!(short.ends_with('…'));
    assert_eq!(cut("abcdef", 4), "abc…");
    assert_eq!(cut("ab   cdef", 6), "ab…", "no spaces before the mark");
    assert_eq!(
        cut("日本語テキスト", 7),
        "日本語…",
        "wide letters take two columns"
    );
    assert_eq!(cut("abc", 3), "abc");
}
