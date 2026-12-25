//! Repository facts (`docs/concepts/repository-facts.md`), for what `docs/reference/cli/facts.md` cannot show:
//! addressing `.` from inside a checkout and its worktree (facts are always the main checkout's `HEAD`'s), the
//! read-only guarantee, and `--contract` keeping documents whose contract could not be read.

mod common;

use std::fmt::Write;
use std::path::Path;

use common::{World, run};

#[cfg(feature = "test-hooks")]
const TASKS: &str = "notebook/tasks/tasks.facts.json";

/// The ids of the tasks in a `grove facts --json` document.
#[cfg(feature = "test-hooks")]
fn task_ids(document: &serde_json::Value) -> Vec<String> {
    document["document"]["tasks"]
        .as_array()
        .expect("a tasks/1 document's tasks")
        .iter()
        .map(|t| {
            t["id"]
                .as_str()
                .expect("a task id")
                .rsplit('/')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

/// Today is pinned (its summary counts tasks to review): only with the `test-hooks` feature.
#[cfg(feature = "test-hooks")]
#[test]
fn dot_is_the_main_checkouts_head_from_the_checkout_and_its_worktree() {
    let world = World::facts();
    let notebook = world.src("notebook");
    let head = world.git(&notebook, &["rev-parse", "HEAD"]).trim().to_string();
    let blob = world
        .git(&notebook, &["rev-parse", &format!("HEAD:{TASKS}")])
        .trim()
        .to_string();
    let draft = world.src("worktrees/notebook/draft");
    // The worktree's branch commits a document of its own: it is never read.
    let draft_blob = world
        .git(&draft, &["rev-parse", &format!("HEAD:{TASKS}")])
        .trim()
        .to_string();
    assert_ne!(blob, draft_blob);

    for dir in [notebook.clone(), notebook.join("notebook/tasks"), draft.clone()] {
        let mut status = world.grove(&["status", ".", "--json"]);
        status.current_dir(&dir);
        let out = run(status);
        assert_eq!(out.code, 0, "{}: {}", dir.display(), out.stdout);
        let json = out.json();
        assert_eq!(json["facts"]["commit"], head.as_str(), "{}", dir.display());
        let docs = json["facts"]["documents"].as_array().unwrap();
        let tasks = docs
            .iter()
            .find(|d| d["path"] == TASKS)
            .expect("the tasks document");
        assert_eq!(tasks["blob"], blob.as_str());
        assert_eq!(tasks["commit"], head.as_str());
        assert_eq!(tasks["summary"], "4 active, 3 to review");

        let mut facts = world.grove(&["facts", ".", "--contract", "tasks/1", "--json"]);
        facts.current_dir(&dir);
        let out = run(facts);
        assert_eq!(out.code, 0, "{}: {}", dir.display(), out.stdout);
        let json = out.json();
        let repos = json["repos"].as_array().unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0]["name"], "notebook");
        assert_eq!(repos[0]["commit"], head.as_str());
        let docs = repos[0]["documents"].as_array().unwrap();
        assert_eq!(docs.len(), 1, "only tasks/1: {docs:?}");
        assert_eq!(docs[0]["blob"], blob.as_str());
        // HEAD's tasks, not the working tree's uncommitted edit nor the worktree's draft.
        assert_eq!(
            task_ids(&docs[0]),
            [
                "orchestrator-sampling.md",
                "publish-guide.md",
                "write-notes.md",
                "try-search.md",
                "README.md"
            ]
        );
    }

    // A path addresses its repository as `.` does.
    let out = run(world.grove(&["facts", &draft.display().to_string(), "--json"]));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.json()["repos"][0]["commit"], head.as_str());
}

#[test]
fn a_filtered_read_keeps_documents_whose_contract_is_unknown() {
    let world = World::facts();
    let out = run(world.grove(&["facts", "broken", "--contract", "build-info/1", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stdout);
    let json = out.json();
    let docs = json["repos"][0]["documents"].as_array().unwrap();
    let paths: Vec<&str> = docs.iter().map(|d| d["path"].as_str().unwrap()).collect();
    // bad.facts.json is not JSON and big.facts.json is not read: either may be build-info/1. schema.facts.json says
    // tasks/1, so it is not.
    assert_eq!(paths, ["bad.facts.json", "big.facts.json"]);
    for doc in docs {
        assert!(doc["contract"].is_null(), "{doc}");
        assert!(doc["unknown"].is_string(), "{doc}");
        assert!(doc.get("document").is_none(), "{doc}");
        assert_eq!(doc["source"], format!("facts:{}", doc["path"].as_str().unwrap()));
    }

    // A contract no document has, in a repository whose documents all read: nothing, and not partial.
    let out = run(world.grove(&["facts", "notebook", "--contract", "nothing/1", "--json"]));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.json()["repos"][0]["documents"], serde_json::json!([]));
}

#[test]
fn status_is_partial_only_for_unknown_documents() {
    let world = World::facts();
    for (repo, code) in [("notebook", 0), ("plain", 0), ("stray", 0), ("broken", 3)] {
        let out = run(world.grove(&["status", repo, "--json"]));
        assert_eq!(out.code, code, "{repo}: {}", out.stdout);
        let human = run(world.grove(&["status", repo]));
        assert_eq!(human.code, code, "{repo}: {}", human.stdout);
    }
    let json = run(world.grove(&["status", "broken", "--json"])).json();
    let docs = json["facts"]["documents"].as_array().unwrap();
    assert_eq!(docs.len(), 3);
    for doc in docs {
        assert!(doc["unknown"].is_string(), "{doc}");
        assert!(doc.get("summary").is_none(), "{doc}");
    }
    assert_eq!(docs[1]["unknown"], "over 1 MiB");
}

/// Everything grove must not change in a checkout: HEAD, local branches and tags, the index's bytes, and every
/// working-tree file (as `tests/read_only.rs` checks for the base world).
fn fingerprint(world: &World, checkout: &Path) -> String {
    let mut print = String::new();
    print += &world.git(checkout, &["rev-parse", "HEAD"]);
    print += &world.git(checkout, &["rev-parse", "--symbolic-full-name", "HEAD"]);
    print += &world.git(
        checkout,
        &["for-each-ref", "refs/heads", "refs/tags", "refs/notes"],
    );
    let index = world.git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    writeln!(print, "{:?}", std::fs::read(index.trim()).unwrap()).unwrap();
    let mut files = vec![checkout.to_path_buf()];
    while let Some(path) = files.pop() {
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            let mut entries: Vec<_> = std::fs::read_dir(&path)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            files.extend(entries);
        } else {
            writeln!(print, "{} {:?}", path.display(), std::fs::read(&path).unwrap()).unwrap();
        }
    }
    print
}

#[test]
fn reading_facts_changes_no_repository() {
    let world = World::facts();
    let checkouts: Vec<_> = ["notebook", "worktrees/notebook/draft", "broken", "stray", "plain"]
        .iter()
        .map(|c| world.src(c))
        .collect();
    let before: Vec<String> = checkouts.iter().map(|c| fingerprint(&world, c)).collect();

    for args in [
        &["facts"][..],
        &["facts", "--json"],
        &["facts", "notebook", "--contract", "tasks/1", "--json"],
        &["status", "notebook"],
        &["status", "notebook", "--json"],
        &["status", "broken"],
        &["status", "plain", "--json"],
    ] {
        let out = run(world.grove(args));
        assert!([0, 3].contains(&out.code), "grove {args:?}: {}", out.stderr);
    }
    let mut from_worktree = world.grove(&["facts", "."]);
    from_worktree.current_dir(world.src("worktrees/notebook/draft"));
    assert_eq!(run(from_worktree).code, 0);

    for (checkout, before) in checkouts.iter().zip(&before) {
        assert_eq!(
            &fingerprint(&world, checkout),
            before,
            "{} changed",
            checkout.display()
        );
    }
}

/// The pack files of a repository's object store, to show nothing was fetched into it.
fn packs(git_dir: &Path) -> Vec<String> {
    let mut packs: Vec<String> = std::fs::read_dir(git_dir.join("objects/pack"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    packs.sort();
    packs
}

/// In a partial clone (`--filter=blob:none`) a facts document's blob is missing: grove reads no blob it does not
/// have (no lazy fetch, which would reach the network and write packs into the repository), and the document is
/// unknown.
#[test]
fn a_partial_clone_is_never_fetched_into() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    world.git(&remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", remote.display());
    world.git(
        &world.home.join("src"),
        &["clone", "-q", "--no-checkout", "--filter=blob:none", &url, "lazy"],
    );
    let lazy = world.src("lazy");
    let before = packs(&lazy.join(".git"));

    let out = run(world.grove(&["facts", "lazy", "--json"]));
    assert_eq!(out.code, 3, "{}{}", out.stdout, out.stderr);
    let docs = out.json()["repos"][0]["documents"].as_array().unwrap().clone();
    assert_eq!(docs.len(), 2);
    for doc in &docs {
        assert!(doc["unknown"].is_string(), "{doc}");
    }
    assert_eq!(run(world.grove(&["status", "lazy"])).code, 3);
    assert_eq!(run(world.grove(&["inbox", "lazy"])).code, 3);
    assert_eq!(packs(&lazy.join(".git")), before);
}

/// A replace ref (`git replace`) does not change what grove reads: every read runs with `GIT_NO_REPLACE_OBJECTS=1`,
/// so a document's blob is the one its tree names, not the one `refs/replace/` swaps in.
#[test]
fn a_replace_ref_does_not_change_a_read() {
    let world = World::facts();
    let notebook = world.src("notebook");
    let path = "notebook/tasks/tasks.facts.json";
    let blob = world
        .git(&notebook, &["rev-parse", &format!("HEAD:{path}")])
        .trim()
        .to_string();
    let before = run(world.grove(&["facts", "notebook", "--json"]));
    assert_eq!(before.code, 0, "{}{}", before.stdout, before.stderr);

    let other = world.root.join("other.json");
    std::fs::write(&other, "{\"contract\": \"replaced/1\"}\n").unwrap();
    let other = world
        .git(&notebook, &["hash-object", "-w", other.to_str().unwrap()])
        .trim()
        .to_string();
    world.git(&notebook, &["replace", &blob, &other]);
    // git itself now reads the replacement.
    assert!(
        world
            .git(&notebook, &["show", &format!("HEAD:{path}")])
            .contains("replaced/1")
    );

    let after = run(world.grove(&["facts", "notebook", "--json"]));
    assert_eq!(after.code, 0, "{}{}", after.stdout, after.stderr);
    assert!(!after.stdout.contains("replaced/1"), "{}", after.stdout);
    // The same facts, whenever each read was made.
    assert_eq!(
        without_observed_at(after.json()["repos"].clone()),
        without_observed_at(before.json()["repos"].clone())
    );
}

/// `value` with every `observed_at` removed, at any depth: two reads compare equal across a second's tick.
fn without_observed_at(mut value: serde_json::Value) -> serde_json::Value {
    match &mut value {
        serde_json::Value::Object(map) => {
            map.remove("observed_at");
            for v in map.values_mut() {
                *v = without_observed_at(v.take());
            }
        }
        serde_json::Value::Array(items) => {
            for v in items.iter_mut() {
                *v = without_observed_at(v.take());
            }
        }
        _ => {}
    }
    value
}

/// git before 2.45 ignores `GIT_NO_LAZY_FETCH`. With such a git (a stub that says 2.44.0 and, as that git would,
/// drops the variable), grove reads no object in a partial clone, since a read could fetch: its facts are unknown,
/// naming the git version, and nothing is fetched into it. A full clone still reads as before.
#[test]
fn a_partial_clone_is_not_read_with_a_git_before_2_45() {
    let world = World::facts();
    let real = common::which("git");
    std::fs::remove_file(world.bin.join("git")).unwrap();
    world.stub(
        "git",
        &format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'git version 2.44.0'; exit 0; fi\n\
             unset GIT_NO_LAZY_FETCH\nexec '{}' \"$@\"\n",
            real.display()
        ),
    );
    let remote = world.root.join("remotes/notebook.git");
    world.git(&remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", remote.display());
    world.git(
        &world.home.join("src"),
        &["clone", "-q", "--no-checkout", "--filter=blob:none", &url, "lazy"],
    );
    let lazy = world.src("lazy");
    let before = packs(&lazy.join(".git"));

    let out = run(world.grove(&["facts", "lazy", "--json"]));
    assert_eq!(out.code, 3, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("git 2.44"), "{}", out.stdout);
    let status = run(world.grove(&["status", "lazy"]));
    assert_eq!(status.code, 3, "{}{}", status.stdout, status.stderr);
    assert!(status.stdout.contains("git 2.44"), "{}", status.stdout);
    let inbox = run(world.grove(&["inbox", "lazy"]));
    assert_eq!(inbox.code, 3, "{}{}", inbox.stdout, inbox.stderr);
    assert!(
        inbox
            .stdout
            .contains("lazy: not read: a partial clone, and git 2.44"),
        "{}",
        inbox.stdout
    );
    assert!(!inbox.stdout.contains("lazy: git "), "{}", inbox.stdout);
    assert_eq!(packs(&lazy.join(".git")), before);

    let full = run(world.grove(&["facts", "notebook", "--json"]));
    assert_eq!(full.code, 0, "{}{}", full.stdout, full.stderr);
    assert!(!full.stdout.contains("git 2.44"), "{}", full.stdout);
}

/// A `HEAD` that names a broken ref is not "no commit yet": the facts are unknown, and the command is partial.
#[test]
fn a_broken_head_is_partial_not_empty() {
    let world = World::facts();
    let plain = world.src("plain");
    std::fs::write(
        plain.join(".git/refs/heads/broken"),
        "0000000000000000000000000000000000000001\n",
    )
    .unwrap();
    world.git(&plain, &["symbolic-ref", "HEAD", "refs/heads/broken"]);
    let out = run(world.grove(&["facts", "plain", "--json"]));
    assert_eq!(out.code, 3, "{}{}", out.stdout, out.stderr);
    assert!(out.json()["repos"][0]["unknown"].is_string(), "{}", out.stdout);

    // A repository with no commit yet has no facts, and is not partial.
    world.git(&world.home.join("src"), &["init", "-q", "unborn"]);
    let out = run(world.grove(&["facts", "unborn", "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
}

/// A document whose file name is not UTF-8 is read by its blob's id, like any other.
#[test]
fn a_file_name_that_is_not_utf8_is_read() {
    use std::os::unix::ffi::OsStrExt;
    let world = World::facts();
    let plain = world.src("plain");
    let name = std::ffi::OsStr::from_bytes(b"odd\xff.facts.json");
    std::fs::write(plain.join(name), r#"{"contract": "odd/1"}"#).unwrap();
    world.git(&plain, &["add", "-A"]);
    world.git(&plain, &["commit", "-q", "-m", "an odd name"]);
    let out = run(world.grove(&["facts", "plain", "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.json()["repos"][0]["documents"][0]["contract"], "odd/1");
}

/// Only regular files are documents (Daniel, 2026-12-23): a symlink or a submodule (gitlink) named `*.facts.json`
/// is skipped, neither unknown nor partial.
#[test]
fn symlinks_and_gitlinks_are_skipped() {
    let world = World::facts();
    let plain = world.src("plain");
    std::os::unix::fs::symlink("README", plain.join("link.facts.json")).unwrap();
    world.git(&plain, &["add", "link.facts.json"]);
    let head = world.git(&plain, &["rev-parse", "HEAD"]);
    world.git(
        &plain,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},sub.facts.json", head.trim()),
        ],
    );
    world.git(
        &plain,
        &["commit", "-q", "-m", "a symlink and a gitlink named like facts"],
    );
    let tree = world.git(&plain, &["ls-tree", "HEAD"]);
    assert!(tree.contains("120000") && tree.contains("160000"), "{tree}");
    let out = run(world.grove(&["facts", "plain", "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.json()["repos"][0]["documents"], serde_json::json!([]));
    assert_eq!(run(world.grove(&["status", "plain"])).code, 0);
}

/// Write `count` tree entries `NAME-N.facts.json` in plain that all name one blob of `bytes` (no working-tree
/// files), and commit them.
fn many_documents(world: &World, count: usize, bytes: &[u8]) {
    let plain = world.src("plain");
    let blob_file = world.root.join("blob.json");
    std::fs::write(&blob_file, bytes).unwrap();
    let oid = world.git(&plain, &["hash-object", "-w", &blob_file.display().to_string()]);
    for n in 0..count {
        world.git(
            &plain,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{},docs/d-{n:03}.facts.json", oid.trim()),
            ],
        );
    }
    world.git(&plain, &["commit", "-q", "-m", "many documents"]);
}

/// A repository's documents are capped, by count (64) and by total size (8 MiB, from `cat-file -s` before reading):
/// what is past a cap is not read, and is unknown (partial).
#[test]
fn documents_are_capped_per_repository() {
    let world = World::facts();
    many_documents(&world, 70, br#"{"contract": "small/1"}"#);
    let out = run(world.grove(&["facts", "plain", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let docs = out.json()["repos"][0]["documents"].as_array().unwrap().clone();
    assert_eq!(docs.len(), 70);
    assert!(docs[..64].iter().all(|d| d["contract"] == "small/1"));
    for doc in &docs[64..] {
        assert_eq!(
            doc["unknown"], "not read: more than 64 documents in the tree",
            "{doc}"
        );
    }

    let world = World::facts();
    let mut big = br#"{"contract": "big/1", "pad": ""#.to_vec();
    big.extend(std::iter::repeat_n(b'x', 1000 * 1024));
    big.extend(br#""}"#);
    many_documents(&world, 10, &big);
    let out = run(world.grove(&["status", "plain", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let docs = out.json()["facts"]["documents"].as_array().unwrap().clone();
    assert_eq!(docs.len(), 10);
    let read = docs.iter().filter(|d| d["contract"] == "big/1").count();
    assert_eq!(read, 8);
    for doc in &docs[8..] {
        assert_eq!(
            doc["unknown"], "not read: the documents in the tree pass 8 MiB",
            "{doc}"
        );
    }
}

/// `grove sync`'s fetch runs with `GIT_NO_LAZY_FETCH` as every git command does, and still fetches into a partial
/// clone: it brings what the remote sends, by the clone's own filter.
#[test]
fn grove_sync_still_fetches_into_a_partial_clone() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    world.git(&remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", remote.display());
    let src = world.home.join("src");
    world.git(&src, &["clone", "-q", "--filter=blob:none", &url, "lazy"]);
    world.git(&world.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = world.root.join("elsewhere");
    std::fs::write(elsewhere.join("NEW"), "new\n").unwrap();
    world.git(&elsewhere, &["add", "NEW"]);
    world.git(&elsewhere, &["commit", "-q", "-m", "from elsewhere"]);
    world.git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
    let pushed = world.git(&elsewhere, &["rev-parse", "HEAD"]);

    let out = run(world.grove(&["sync", "lazy"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let lazy = world.src("lazy");
    assert_eq!(world.git(&lazy, &["rev-parse", "origin/main"]), pushed);
}

/// `grove facts --json` is written a repository at a time (8 read at once): over every repository of the world
/// (more than 8) it is still one JSON document, each repository once, in order; with none, `"repos": []`.
#[test]
fn facts_json_over_every_repository_is_one_document() {
    let world = World::facts();
    let all = run(world.grove(&["ls", "--json"])).json();
    let names: Vec<&str> = all["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert!(names.len() > 8, "{names:?}");
    let out = run(world.grove(&["facts", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["schema"], "grove/1");
    assert_eq!(json["command"], "facts");
    let listed: Vec<&str> = json["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(listed, names);
    // The envelope written around each repository is serde's pretty form.
    assert!(
        out.stdout
            .starts_with("{\n  \"schema\": \"grove/1\",\n  \"command\": \"facts\",\n  \"repos\": [\n    {\n")
    );
    assert!(out.stdout.ends_with("\n    }\n  ]\n}\n"));

    let ws = world.home.join(".workstation");
    let config = ws.join("grove/grove.toml");
    std::fs::write(&config, "version = 1\n\n[discover]\nscan = [\"~/nowhere/*\"]\n").unwrap();
    world.git(&ws, &["commit", "-q", "-am", "no repositories"]);
    let out = run(world.grove(&["facts", "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.json()["repos"], serde_json::json!([]));
    assert!(out.stdout.ends_with("\"repos\": []\n}\n"), "{}", out.stdout);
}

/// A document of a contract grove does not know is still checked as JSON, as a value parse checks it: a number out
/// of range, a lone surrogate escape, a string that is not UTF-8, or nesting past `serde_json`'s limit (128 levels)
/// is unknown, and the read is partial, in `grove facts` and `grove status` alike.
#[test]
fn invalid_json_of_any_contract_is_unknown() {
    let deep = |levels: usize| {
        let inner = levels - 1;
        format!(
            r#"{{"contract": "x/1", "d": {}0{}}}"#,
            "[".repeat(inner),
            "]".repeat(inner)
        )
        .into_bytes()
    };
    let bad: [(&str, Vec<u8>); 4] = [
        ("range", br#"{"contract": "x/1", "d": 1e999}"#.to_vec()),
        ("surrogate", br#"{"contract": "x/1", "d": "\ud800"}"#.to_vec()),
        ("utf8", b"{\"contract\": \"x/1\", \"d\": \"\xff\"}".to_vec()),
        ("deep", deep(128)),
    ];
    for (name, bytes) in &bad {
        let world = World::facts();
        let plain = world.src("plain");
        std::fs::write(plain.join(format!("{name}.facts.json")), bytes).unwrap();
        world.git(&plain, &["add", "-A"]);
        world.git(&plain, &["commit", "-q", "-m", "an invalid document"]);

        let out = run(world.grove(&["facts", "plain", "--json"]));
        assert_eq!(out.code, 3, "{name}: {}{}", out.stdout, out.stderr);
        let json = out.json();
        let doc = &json["repos"][0]["documents"][0];
        assert!(doc["contract"].is_null(), "{name}: {doc}");
        assert!(doc.get("document").is_none(), "{name}: {doc}");
        let reason = doc["unknown"].as_str().unwrap_or_else(|| panic!("{name}: {doc}"));
        assert!(reason.starts_with("not JSON: "), "{name}: {reason}");

        let human = run(world.grove(&["facts", "plain"]));
        assert_eq!(human.code, 3, "{name}: {}", human.stdout);
        assert!(
            human.stdout.contains("  ? not JSON: "),
            "{name}: {}",
            human.stdout
        );
        assert!(!human.stdout.contains("not kept"), "{name}: {}", human.stdout);
        assert_eq!(run(world.grove(&["status", "plain"])).code, 3, "{name}");
        assert_eq!(run(world.grove(&["status", "plain", "--json"])).code, 3, "{name}");
        // The inbox's facts source too, for a document of any contract (it reads them all, filtering by contract).
        let inbox = run(world.grove(&["inbox", "--json"]));
        let facts = &inbox.json()["sources"]["facts"];
        assert!(facts.to_string().contains("plain: "), "{name}: {facts}");
    }

    // One level less reads, and is printed. (Nested under `repos` and `documents`, it is deeper than serde_json
    // reads in grove's own output: the test looks at the text.)
    let world = World::facts();
    let plain = world.src("plain");
    std::fs::write(plain.join("deep.facts.json"), deep(127)).unwrap();
    world.git(&plain, &["add", "-A"]);
    world.git(&plain, &["commit", "-q", "-m", "a deep document"]);
    let out = run(world.grove(&["facts", "plain", "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains(r#""contract": "x/1""#), "{}", out.stdout);
    assert!(!out.stdout.contains(r#""unknown""#), "{}", out.stdout);
    assert_eq!(run(world.grove(&["facts", "plain"])).code, 0);
    assert_eq!(run(world.grove(&["status", "plain"])).code, 0);
}
