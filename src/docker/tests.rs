use std::os::unix::net::UnixListener;

use serde_json::json;

use super::*;
use crate::logs::tests::Folder;
use crate::sys::Proc;

/// One made so many seconds before the thousandth.
fn found(name: &str, image: &str, age: f64) -> Found {
    Found { id: format!("{name:0<64}"), name: name.into(), image: image.into(), created: 1000.0 - age, ..Found::default() }
}

/// An agent in a folder, with commands that began so many seconds before the thousandth.
fn user(folder: &str, clients: &[(&str, f64)]) -> User {
    let words = |args: &str| args.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let clients = clients.iter().map(|(args, age)| (call(&words(args)).unwrap(), 1000.0 - age)).collect();
    User { folders: vec![folder.into()], clients, ..User::default() }
}

fn whose(running: &[Found], agents: &[User]) -> Vec<Vec<usize>> {
    users(running, agents, starters(running, agents))
}

fn of(c: Found, agents: &[User]) -> Vec<usize> {
    whose(&[c], agents).remove(0)
}

const NOBODY: [usize; 0] = [];

#[test]
fn what_the_engine_tells() {
    let folder = Folder::new();
    ["shop/.git/HEAD", "cart/.git/HEAD", "notes/.git"].iter().for_each(|path| fs::create_dir_all(folder.0.join(path)).unwrap());
    let place = |path: &str| folder.0.join(path).to_string_lossy().into_owned();
    let labels = json!({"com.docker.compose.project.working_dir": place("shop/infra")});
    let bound = ["cart", "shop/src", "shop/web"].map(|path| json!({"Type": "bind", "Source": format!("/host_mnt{}", place(path))}));
    let said = json!([
        {"Id": "a1", "Names": ["/shop-db-2"], "Image": "postgres:17", "State": "running", "Status": "Up 2 hours (unhealthy)", "Created": 5, "Labels": labels, "Mounts": bound},
        {"Id": "b2", "Names": ["/quirky_newton"], "Image": "node", "State": "running", "Status": "Up About a minute", "Labels": {},
            "Mounts": [{"Type": "volume", "Source": "/var/lib/x"}, bound[0], bound[1], bound[2]]},
        {"Id": "c3", "Names": ["/x"], "Image": "x", "State": "restarting", "Status": "Restarting (1) 5 seconds ago", "Labels": null, "Mounts": null},
        {"Names": ["/without-a-number"]},
    ]);
    let all = found_in(&said, 10_000.0);
    assert_eq!(all.iter().map(|c| &*c.name).collect::<Vec<_>>(), ["shop-db-2", "quirky_newton", "x"]);
    assert_eq!((all[0].health, all[0].started, all[0].placed, all[0].created), (Health::Unhealthy, 2800.0, true, 5.0));
    assert_eq!(all[0].folders, [folder.0.join("shop")]); // where it was started counts, not what it reads there
    assert_eq!((all[1].started, all[1].placed), (9940.0, false));
    assert!(all[0].repository && all[1].repository);
    assert_eq!(all[1].folders, [folder.0.join("cart"), folder.0.join("shop")]);
    assert_eq!((all[2].health, all[2].started, all[2].folders.len()), (Health::Restarting, 10_000.0, 0));
    // Without a repository all below the folder belongs to it; an empty `.git` makes none.
    let plain = json!([{"Id": "p", "Names": ["/p"], "Labels": {"devcontainer.local_folder": place("notes")}}]);
    let plain = found_in(&plain, 0.0).remove(0);
    assert_eq!((plain.folders, plain.placed, plain.repository), (vec![folder.0.join("notes")], true, false));
    // One started in the user's own folder is of no project: every agent works somewhere below that.
    let home = json!([{"Id": "d", "Names": ["/d"], "Labels": {"com.docker.compose.project.working_dir": HOME.to_string_lossy()}}]);
    assert_eq!((found_in(&home, 0.0)[0].folders.len(), found_in(&home, 0.0)[0].placed), (0, false));
    assert_eq!(found_in(&json!({"message": "no"}), 0.0), []);
}

#[test]
fn an_image_without_its_registry() {
    assert_eq!(image("470715245012.dkr.ecr.eu-central-1.amazonaws.com/shop/worker:2.4"), "worker:2.4");
    assert_eq!(image("cgr.dev/chainguard/minio:latest"), "minio");
    assert_eq!(image("cgr.dev/chainguard/minio@sha256:0123456789abcdef"), "minio");
    assert_eq!(image("sha256:0123456789abcdef0123"), "0123456789ab");
}

#[test]
fn how_long_it_is_up() {
    let told = [
        ("Up 5 seconds", 5.0),
        ("Up Less than a second", 0.0),
        ("Up About an hour (healthy)", 3600.0),
        ("Up 3 weeks", 1_814_400.0),
        ("Exited (0)", 0.0),
    ];
    assert!(told.iter().all(|(status, seconds)| up_for(status) == *seconds));
}

#[test]
fn whose_a_container_is() {
    let agents = [user("/w/shop", &[]), user("/w/shop/web", &[]), user("/w/atlas", &[]), user("/w", &[])];
    let shop = |placed| Found { folders: vec!["/w/shop".into()], placed, ..found("shop-db-1", "postgres:17", 60.0) };
    // All who work in the project, but not who works in the folder of all projects.
    assert_eq!(of(shop(true), &agents), [0, 1]);
    assert_eq!(of(found("old", "redis", 60.0), &agents), NOBODY);
    assert_eq!(of(Found { folders: vec!["/w/atlas".into(), "/w/shop/web".into()], ..shop(false) }, &agents), [1, 2]);
    // Who talks to it, wherever that is; a project keeps those who work there.
    let talks = [user("/w/shop", &[]), user("/w/atlas", &[("docker exec -it shop-db-1 npm run psql", 3.0)])];
    assert_eq!(of(shop(true), &talks), [0, 1]);
    assert_eq!(of(shop(false), &talks), [1]);
    // By its number as well, but the start of a word is not one.
    let number = found("shop-db-1", "", 0.0).id;
    assert_eq!(of(shop(false), &[user("/", &[(&format!("docker logs -f {}", &number[..12]), 3.0)])]), [0]);
    assert_eq!(of(found("shop-db-1", "x", 60.0), &[user("/", &[("docker logs -f shop", 3.0)])]), NOBODY);
    // One that began before talks to another one, which had the name until then.
    assert_eq!(of(shop(false), &[user("/", &[("docker exec shop-db-1 sleep 900", 90.0)])]), NOBODY);
}

#[test]
fn a_name_belongs_to_who_gave_it_last() {
    let named = |image: &str, from: f64, until: f64| User {
        named: vec![Named { name: "cache".into(), image: image.into(), from, until }],
        ..user("/w/atlas", &[])
    };
    let redis = |from, until| named("redis", from, until);
    let cache = || found("cache", "redis", 100.0); // made at 900
    assert_eq!(of(cache(), &[user("/w/shop", &[]), redis(300.0, 899.0)]), [1]); // the user had to allow it first
    assert_eq!(of(cache(), &[redis(950.0, 960.0)]), NOBODY); // it was there before
    assert_eq!(of(cache(), &[redis(700.0, 800.0)]), NOBODY); // that one has gone since, and somebody made it again
    assert_eq!(of(cache(), &[redis(500.0, 1100.0), redis(890.0, 1100.0)]), [1]); // the first one's is gone
    assert_eq!(of(cache(), &[redis(890.0, 901.0), redis(890.0, 901.0)]), [0, 1]); // one goes on from a copy of the other
    // The name again, but of something else.
    assert_eq!(of(cache(), &[named("postgres", 899.0, 901.0)]), NOBODY);
    assert_eq!(of(cache(), &[named("$IMAGE", 899.0, 901.0)]), [0]);
    assert_eq!(of(found("cache", "sha256:0123", 100.0), &[named("shop:dev", 899.0, 901.0)]), [0]); // built again since
    let seen = User { begun: vec![cache().id], ..user("/w/atlas", &[]) };
    assert_eq!(of(cache(), &[redis(950.0, 960.0), seen]), [1]);
}

#[test]
fn whose_a_container_is_that_docker_named() {
    let run = "docker run --rm -v /x:/x node:22 npm test";
    let agents = [user("/a", &[(run, 63.0)]), user("/b", &[(run, 22.0)])];
    let (first, second, third) =
        (found("quirky_newton", "node:22", 60.0), found("bold_curie", "node:22", 20.0), found("sad_bell", "node:22", 5.0));
    // Each command started one, in their order, in whichever the engine tells them; the third one is of nobody here.
    assert_eq!(whose(&[third.clone(), second.clone(), first.clone()], &agents), [vec![], vec![1], vec![0]]);
    // Both had to fetch the image first.
    let late = [Found { created: 990.0, ..first.clone() }, Found { created: 991.0, ..second.clone() }];
    assert_eq!(whose(&late, &agents), [[0], [1]]);
    // Two in the same second may be either's.
    let same = [first.clone(), Found { created: first.created, ..second.clone() }];
    assert_eq!(whose(&same, &[user("/a", &[(run, 63.0)]), user("/b", &[(run, 63.0)])]), [[0, 1], [0, 1]]);
    assert_eq!(whose(&same, &[user("/a", &[(run, 63.0), (run, 62.0)])]), [[0], [0]]);
    // The command of one that is known already has not started the next one as well.
    let agents = [User { begun: vec![first.id.clone()], ..agents[0].clone() }, agents[1].clone()];
    assert_eq!(whose(&[first.clone(), second.clone()], &agents), [[0], [1]]);
    // One that was there before, of another image, or with a name that somebody gave it is not their work.
    assert_eq!(of(found("old_bell", "node:22", 90.0), &agents), NOBODY);
    assert_eq!(of(found("new_bell", "node:20", 5.0), &agents), NOBODY);
    assert_eq!(of(found("my-app", "node:22", 5.0), &agents), NOBODY);
}

#[test]
fn a_worktree_is_a_project_of_its_own() {
    let folder = Folder::new();
    let place = |path: &str| folder.0.join(path);
    ["shop/.git/HEAD", "shop/web", "shop/trees/new"].iter().for_each(|path| fs::create_dir_all(place(path)).unwrap());
    fs::write(place("shop/trees/new/.git"), "gitdir: x").unwrap();
    let db = Found { folders: vec![place("shop")], placed: true, repository: true, ..found("db", "x", 1.0) };
    let agents = ["shop", "shop/web", "shop/trees/new"].map(|path| User { folders: vec![place(path)], ..User::default() });
    assert_eq!(of(db, &agents), [0, 1]);
}

#[test]
fn a_folder_with_two_names() {
    let of =
        |project: &str, folder| of(Found { folders: vec![project.into()], placed: true, ..found("db", "x", 1.0) }, &[user(folder, &[])]);
    assert_eq!(of("/tmp/shop", "/private/tmp/shop").len(), usize::from(MAC));
    assert_eq!(of("/shop", "/private/shop"), NOBODY);
}

fn procs(all: &[(i32, &str)]) -> Procs {
    all.iter().map(|(pid, args)| (*pid, Proc { args: args.to_string(), ..Default::default() })).collect()
}

#[test]
fn an_engine_that_does_not_run_is_left_alone() {
    let folder = Folder::new();
    let socket = |path: &str| {
        let path = folder.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::mem::forget(UnixListener::bind(&path).unwrap());
        path
    };
    // Docker Desktop is there without its virtual machine while that sleeps.
    let desktop = socket(if MAC { ".docker/run/d.sock" } else { ".docker/desktop/docker.sock" });
    let app = "/Applications/Docker.app/Contents/MacOS/com.docker.backend services";
    let machine = "/Applications/Docker.app/Contents/MacOS/com.docker.virtualization --kernel x";
    assert_eq!(runs(&desktop, &procs(&[(1, "zsh"), (2, app), (3, machine)])), Some(3));
    let others = [(2, app), (4, "/sdk/emulator/qemu-system-aarch64 -avd Pixel"), (5, "rg com.docker.virtualization")];
    assert_eq!(runs(&desktop, &procs(&others)), None);
    // It counts as well where its usual place only leads to it.
    std::os::unix::fs::symlink(&desktop, folder.0.join("link.sock")).unwrap();
    assert_eq!(runs(&folder.0.join("link.sock"), &procs(&[(2, app)])), None);
    // On Linux the system may listen in the place of an engine, and another user's engine tells nothing about this one.
    let (me, plain) = (std::process::id() as i32, socket("docker.sock"));
    let dockerd = "/usr/bin/dockerd -H fd://";
    assert_eq!(runs(&plain, &procs(&[(1, "zsh")])).is_some(), MAC);
    assert!(runs(&plain, &procs(&[(me, dockerd)])).is_some_and(|it| MAC || it == me as u64));
    let is_mine = sys::owner("/proc/1") == sys::owner(&plain);
    assert_eq!(runs(&plain, &procs(&[(1, dockerd)])).is_some(), MAC || is_mine);
    if !MAC {
        // Without Docker Desktop that folder may be the one of the user's own engine.
        let own = socket(".docker/run/docker.sock");
        assert_eq!(runs(&own, &procs(&[(me, "dockerd-rootless.sh"), (me + 1, "dockerd")])), None);
        assert_eq!(runs(&own, &procs(&[(me, "dockerd")])), Some(me as u64));
    }
}

/// An engine that notes what it is asked.
#[derive(Default)]
struct Fake {
    asked: Vec<String>,
    /// All connections that there ever were; the one for events is the first.
    open: Vec<UnixStream>,
    /// The containers it tells about.
    running: Vec<Value>,
    /// How long it takes to list them, or whether it says nothing at all any more.
    slow: Duration,
    hangs: bool,
}

fn engine_at(path: &Path) -> &'static Mutex<Fake> {
    let engine = UnixListener::bind(path).unwrap();
    let fake: &Mutex<Fake> = Box::leak(Box::default());
    std::thread::spawn(move || {
        for from in engine.incoming().map(Result::unwrap) {
            fake.lock().unwrap().open.push(from.try_clone().unwrap());
            std::thread::spawn(move || serve(from, fake));
        }
    });
    fake
}

fn serve(mut from: UnixStream, fake: &Mutex<Fake>) {
    let mut said = [0; 2000];
    while let Ok(n @ 1..) = from.read(&mut said) {
        let kind = String::from_utf8_lossy(&said[..n]).split(['?', ' ']).nth(1).unwrap().to_owned();
        let (running, slow, hangs) = {
            let mut fake = fake.lock().unwrap();
            fake.asked.push(kind.clone());
            (json!(fake.running).to_string(), fake.slow, fake.hangs)
        };
        if hangs {
            continue;
        }
        let parts = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        let answer = match kind.as_str() {
            "/events" => parts.to_owned(),
            "/containers/json" => {
                std::thread::sleep(slow);
                let (a, b) = running.split_at(1);
                format!("{parts}{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n", a.len(), b.len())
            }
            "/containers/gone/stats" => "HTTP/1.1 404 Not Found\r\nContent-Length: 13\r\n\r\n{\"message\":1}".into(),
            kind => {
                if kind.contains("hangs") {
                    continue;
                }
                if kind.contains("late") {
                    std::thread::sleep(MEASURING + EVERY / 2);
                }
                let said = r#"{"cpu_stats":{"cpu_usage":{"total_usage":5}},"memory_stats":{"usage":3221225472,"stats":{"inactive_file":1,"total_inactive_file":1073741824}}}"#;
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{said}", said.len())
            }
        };
        if from.write_all(answer.as_bytes()).is_err() {
            return;
        }
    }
}

fn one(id: &str) -> Value {
    json!({"Id": id, "Names": [format!("/{id}")], "State": "running", "Status": "Up 1 second"})
}

/// Whether something becomes true soon.
fn soon(done: impl Fn() -> bool) -> bool {
    (0..800).any(|_| {
        done() || {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    })
}

fn listening() -> &'static Watch {
    let watch: &Watch = Box::leak(Box::default());
    std::thread::spawn(|| watch.run());
    watch
}

#[test]
fn it_listens_and_asks_only_when_something_happened() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    let asked = || fake.lock().unwrap().asked.clone();
    let opened = || fake.lock().unwrap().open.len();
    let watch = listening();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(opened(), 0); // nobody has seen it run
    watch.seen(Some((path.clone(), 1, Instant::now())));
    assert!(soon(|| watch.shared().told));
    std::thread::sleep(3 * EVERY);
    assert_eq!(asked(), ["/events", "/containers/json"]);

    let happens = |running: Vec<Value>| {
        let mut fake = fake.lock().unwrap();
        fake.running = running;
        fake.open[0].write_all(b"12\r\n{\"Action\":\"start\"}\r\n").unwrap();
    };
    happens(vec![one("gone"), one("db")]);
    let mem = |name: &str| watch.shared().engine.running.iter().find(|c| c.name == name).map(|c| c.mem);
    assert!(soon(|| mem("db") == Some(Some(2.0)) && mem("gone") == Some(None)));
    assert_eq!(asked()[2], "/containers/json");
    // Where there are many, all have their turn.
    happens((0..100).map(|i| one(&i.to_string())).collect());
    assert!(soon(|| watch.shared().engine.running.len() == 100 && watch.shared().engine.running.iter().all(|c| c.mem == Some(2.0))));
    // All that over the same connections: an engine that is about to stop would be started again by a new one. Only a virtual
    // machine that may sleep has none for the list while no container runs.
    assert_eq!(opened(), if MAC { 4 } else { 3 });

    // Once it does not run any more, it is not asked again, and nothing is left of what it told.
    watch.seen(None);
    assert_eq!(watch.shared().engine, Engine::default());
    std::thread::sleep(2 * EVERY);
    let before = asked().len();
    std::thread::sleep(3 * EVERY);
    assert_eq!((asked().len(), &watch.shared().engine), (before, &Engine::default()));
}

#[test]
fn one_that_ends_the_connection_is_left_alone_until_it_was_seen_again() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    fake.lock().unwrap().running = vec![one("db")];
    let watch = listening();
    let opened = || fake.lock().unwrap().open.len();
    let count = || watch.shared().engine.running.len();
    let seen = |engine: u32, at: Instant| watch.seen(Some((path.clone(), engine.into(), at)));
    seen(1, Instant::now());
    assert!(soon(|| watch.shared().told));
    assert_eq!((opened(), count()), (3, 1));
    // An engine that is about to stop closes those that nobody uses at the moment, and goes on telling its events.
    let ends = |i: usize| fake.lock().unwrap().open[i].shutdown(std::net::Shutdown::Both).unwrap();
    ends(1);
    ends(2);
    std::thread::sleep(2 * EVERY);
    seen(1, Instant::now());
    std::thread::sleep(PAUSE / 4);
    assert_eq!(opened(), 3); // it may just have left its process behind
    seen(1, Instant::now() + 2 * PAUSE);
    assert!(soon(|| opened() == 6 && count() == 1));
    // Another one, which has ended since it was seen: on Linux the system may listen in its place.
    let mut other = std::process::Command::new("true").spawn().unwrap();
    other.wait().unwrap();
    seen(other.id(), Instant::now() + 2 * PAUSE);
    assert!(soon(|| watch.shared().told));
    assert_eq!((opened(), count()), if MAC { (9, 1) } else { (6, 0) });
}

#[test]
fn one_that_says_goodbye_is_left_alone() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    let watch = listening();
    watch.seen(Some((path.clone(), 1, Instant::now())));
    assert!(soon(|| watch.shared().told));
    assert_eq!(fake.lock().unwrap().open.len(), 2);
    // With its last words it is about to stop, though the connection is still there.
    fake.lock().unwrap().open[0].write_all(b"0\r\n\r\n").unwrap();
    std::thread::sleep(PAUSE / 2);
    watch.seen(Some((path.clone(), 1, Instant::now())));
    std::thread::sleep(PAUSE / 4);
    assert_eq!(fake.lock().unwrap().open.len(), 2);
}

#[test]
fn an_engine_that_is_slow_is_waited_for_and_one_that_hangs_is_not_believed() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    (fake.lock().unwrap().slow, fake.lock().unwrap().running) = (PATIENCE + EVERY, vec![one("db")]);
    let watch = listening();
    watch.seen(Some((path.clone(), 1, Instant::now())));
    let running = || watch.shared().engine.running.len();
    assert!(soon(|| running() == 1));
    assert_eq!(fake.lock().unwrap().asked.iter().filter(|kind| *kind == "/containers/json").count(), 1);
    // What it said last gets older and older.
    fake.lock().unwrap().hangs = true;
    std::thread::sleep(OLD);
    let at = || watch.shared().at.unwrap();
    let before = at();
    std::thread::sleep(OLD + MEASURING);
    assert_eq!((at(), running()), (before, 1));
}

#[test]
fn a_list_from_before_something_happened_is_not_the_last_one() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    fake.lock().unwrap().slow = PATIENCE + EVERY;
    let watch = listening();
    watch.seen(Some((path.clone(), 1, Instant::now())));
    assert!(soon(|| fake.lock().unwrap().asked.len() == 2)); // it lists nothing, but that takes long
    let mut happens = fake.lock().unwrap();
    (happens.slow, happens.running) = (Duration::ZERO, vec![one("db")]);
    happens.open[0].write_all(b"12\r\n{\"Action\":\"start\"}\r\n").unwrap();
    drop(happens);
    assert!(soon(|| watch.shared().engine.running.len() == 1));
}

#[test]
fn a_container_that_is_slow_or_hangs() {
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let fake = engine_at(&path);
    fake.lock().unwrap().running = vec![one("hangs"), one("late"), one("db")];
    let watch = listening();
    watch.seen(Some((path.clone(), 1, Instant::now())));
    let mem = |name: &str| watch.shared().engine.running.iter().find(|c| c.name == name).and_then(|c| c.mem);
    // One that takes longer than all of them may is measured as well, and one that says nothing does not stand in the way.
    assert!(soon(|| mem("late").is_some() && mem("db").is_some()));
    assert_eq!(mem("hangs"), None);
    // Nor does it keep the list from being new.
    let (at, count) = (watch.shared().at, fake.lock().unwrap().asked.iter().filter(|kind| kind.contains("/db/")).count());
    let again = || fake.lock().unwrap().asked.iter().filter(|kind| kind.contains("/db/")).count() > count;
    assert!(soon(|| watch.shared().at > at && again()));
}

#[test]
fn what_another_engine_told_is_forgotten() {
    let watch = Watch::default();
    let (a, b) = (Path::new("/a.sock"), Path::new("/b.sock"));
    let all = || Engine { host: "Docker".into(), running: vec![found("db", "redis", 1.0)] };
    let count = || watch.shared().engine.running.len();
    watch.seen(Some((a.into(), 1, Instant::now())));
    watch.tell((a, 1), all(), Instant::now(), true);
    watch.seen(Some((a.into(), 1, Instant::now())));
    assert_eq!((count(), watch.shared().told), (1, true));
    watch.seen(Some((b.into(), 2, Instant::now())));
    watch.tell((a, 1), all(), Instant::now(), true); // the last word of the other one
    assert_eq!((count(), watch.shared().told), (0, false));
}

#[test]
fn an_answer_to_its_end() {
    let said = |answer: &str| whole(answer.as_bytes()).ok();
    let yes = |length: usize, said: &str| Some(Some((length, Some(said.as_bytes().to_vec()))));
    let plain = "HTTP/1.1 200 OK\r\nServer: x\r\nContent-Length: 3\r\n\r\n[1]";
    let parts = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n[1\r\n1\r\n]\r\n0\r\n\r\n";
    for answer in [plain, parts] {
        assert_eq!(said(&format!("{answer}HTTP/1.1 200")), yes(answer.len(), "[1]"));
        assert!((0..answer.len()).all(|end| said(&answer[..end]) == Some(None) || end < 9), "{answer}");
    }
    let no = "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(said(no), Some(Some((no.len(), None))));
    for odd in [
        "SSH-2.0-OpenSSH_9.9\r\n\r\n",
        "HTTP/1.1 200 OK\r\n\r\n[1]",
        "HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\n",
    ] {
        assert_eq!(said(odd), None, "{odd}");
    }
}

#[test]
fn it_waits_on_when_a_signal_comes() {
    use std::os::unix::thread::JoinHandleExt;
    extern "C" fn nothing(_: libc::c_int) {}
    // SAFETY: nobody else here uses this signal, and the function does nothing.
    unsafe { libc::signal(libc::SIGUSR2, nothing as *const () as libc::sighandler_t) };
    let folder = Folder::new();
    let path = folder.0.join("d.sock");
    let engine = UnixListener::bind(&path).unwrap();
    let asking =
        std::thread::spawn(move || Talk::begin(&path).unwrap().answer("/containers/json", Instant::now() + Duration::from_secs(5)));
    let mut from = engine.accept().unwrap().0;
    let _ = from.read(&mut [0; 2000]);
    for part in ["HTTP/1.1 200 OK\r\n", "Content-Length: 3\r\n\r\n[1", "]"] {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(10));
            // SAFETY: the thread is there until it is joined.
            unsafe { libc::pthread_kill(asking.as_pthread_t() as _, libc::SIGUSR2) };
        }
        from.write_all(part.as_bytes()).unwrap();
    }
    assert_eq!(asking.join().unwrap().unwrap(), Some(json!([1])));
}
