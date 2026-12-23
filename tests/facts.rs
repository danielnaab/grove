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
