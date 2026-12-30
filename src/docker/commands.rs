//! What a shell command does with containers of Docker. Only what surely runs here counts: no text between quotes, nothing for
//! another computer.

use std::str::Chars;

use crate::words::program_name;

/// What a command of Docker is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// It starts a container: the name it gives to it, and the image.
    Starts(Option<String>, String),
    /// It talks to these.
    Talks(Vec<String>),
}

/// What makes `docker` talk to another engine than usual.
pub const ELSEWHERE: [&str; 3] = ["DOCKER_HOST", "DOCKER_CONTEXT", "DOCKER_CONFIG"];

pub fn is_docker(args: &str) -> bool {
    matches!(program_name(args), "docker" | "com.docker.cli")
}

/// What a command is about, given as its words. None for any that is not Docker's or not about one container, and for one that is
/// sent to another engine.
pub fn call(words: &[String]) -> Option<Call> {
    let mut words = words.iter().map(String::as_str);
    if !is_docker(words.next()?) {
        return None;
    }
    let mut verb = words.next()?;
    while verb.starts_with('-') {
        if ["--context", "--host", "--config"].contains(&verb.split('=').next().unwrap_or(""))
            || verb.starts_with("-c")
            || verb.starts_with("-H")
        {
            return None;
        }
        if matches!(verb, "--log-level" | "-l") {
            words.next();
        }
        verb = words.next()?;
    }
    if verb == "container" {
        verb = words.next()?;
    }
    // The options that stand alone; any other has a value, in the same word or in the next one.
    let (short, long): (&str, &[&str]) = match verb {
        "run" | "create" => (
            "ditPq",
            &[
                "detach",
                "interactive",
                "tty",
                "publish-all",
                "quiet",
                "rm",
                "init",
                "privileged",
                "read-only",
                "no-healthcheck",
                "oom-kill-disable",
                "disable-content-trust",
                "sig-proxy",
                "use-api-socket",
            ],
        ),
        "exec" => ("dit", &["detach", "interactive", "tty", "privileged"]),
        "logs" => ("ft", &["follow", "timestamps", "details"]),
        "attach" => ("", &["no-stdin", "sig-proxy"]),
        "start" => ("ai", &["attach", "interactive"]),
        "stats" => ("a", &["all", "no-stream", "no-trunc"]),
        "top" | "wait" => ("", &[]),
        _ => return None,
    };
    let needs_next = |word: &str| match word.strip_prefix("--") {
        Some(name) => !name.is_empty() && !name.contains('=') && !long.contains(&name),
        // `-it`, `-iu root`, `-p80:80`
        None => word[1..].trim_start_matches(|c| short.contains(c)).chars().count() == 1,
    };
    let (mut name, mut found) = (None, vec![]);
    while let Some(word) = words.next() {
        if word.len() > 1 && word.starts_with('-') {
            let value = if needs_next(word) { words.next() } else { word.split_once('=').map(|(_, value)| value) };
            if word.split('=').next() == Some("--name") {
                name = value.map(str::to_owned);
            }
            continue;
        }
        if matches!(verb, "run" | "create") {
            return Some(Call::Starts(name, word.to_owned())); // what follows runs in it
        }
        found.push(word.to_owned());
        if matches!(verb, "exec" | "top") {
            break;
        }
    }
    (!found.is_empty()).then_some(Call::Talks(found))
}

/// The containers that a shell command starts by a name of its own, with their images.
pub fn named(command: &str) -> Vec<(String, String)> {
    let mut found = vec![];
    // Reading a long one that has nothing to do with it would be for nothing.
    if command.len() < 1 << 16 && command.contains("docker") && command.contains("--name") {
        collect(command, 0, &mut found);
    }
    found
}

/// `depth`: in how many other commands this one stands.
fn collect(command: &str, depth: usize, found: &mut Vec<(String, String)>) {
    if depth > 8 {
        return;
    }
    let (all, inner) = commands(command);
    if all.iter().flatten().any(|word| ELSEWHERE.iter().any(|name| word.strip_prefix(name).is_some_and(|rest| rest.starts_with('=')))) {
        return;
    }
    inner.iter().for_each(|inner| collect(inner, depth + 1, found));
    for words in &all {
        // What only leads to the command itself, with its options and times: `sudo`, `timeout 60`, `if`, `A=b`.
        const LEAD: [&str; 18] = [
            "sudo",
            "time",
            "timeout",
            "nohup",
            "env",
            "exec",
            "command",
            "nice",
            "if",
            "then",
            "do",
            "else",
            "elif",
            "while",
            "until",
            "!",
            "{",
            "caffeinate",
        ];
        let leads = |word: &&String| {
            let is_time = word.trim_end_matches(['s', 'm', 'h']).parse::<f64>().is_ok();
            LEAD.contains(&word.as_str())
                || word.starts_with('-')
                || is_time
                || word.split_once('=').is_some_and(|(name, _)| !name.contains('/'))
        };
        let words = &words[words.iter().take_while(leads).count()..];
        let Some(program) = words.first() else { continue };
        // `zsh -lc "…"`
        if program_name(program).ends_with("sh") && program_name(program) != "ssh" {
            let script = words.iter().position(|word| word.starts_with('-') && !word.starts_with("--") && word.ends_with('c'));
            script.and_then(|at| words.get(at + 1)).into_iter().for_each(|script| collect(script, depth + 1, found));
        }
        if let Some(Call::Starts(Some(name), image)) = call(words)
            && !name.contains(['$', '`'])
        {
            found.push((name, image));
        }
    }
}

/// The single commands in a shell command, each as its words, and what stands in `$(…)` in them: that is run as well. What
/// follows a text in place (`<<`) is left out.
fn commands(text: &str) -> (Vec<Vec<String>>, Vec<String>) {
    let (mut all, mut inner, mut words, mut word) = (vec![], vec![], vec![], None::<String>);
    let mut signs = text.split("<<").next().unwrap_or("").chars();
    while let Some(c) = signs.next() {
        match c {
            '\'' => word.get_or_insert_default().extend(signs.by_ref().take_while(|c| *c != '\'')),
            '"' => {
                let word = word.get_or_insert_default();
                while let Some(c) = signs.next().filter(|c| *c != '"') {
                    match c {
                        '\\' => word.extend(signs.next()),
                        '$' => dollar(&mut signs, word, &mut inner),
                        c => word.push(c),
                    }
                }
            }
            '\\' => match signs.next() {
                Some('\n') | None => {}
                Some(c) => word.get_or_insert_default().push(c),
            },
            '$' => dollar(&mut signs, word.get_or_insert_default(), &mut inner),
            c if c.is_whitespace() || ";|&()".contains(c) => {
                words.extend(word.take());
                if !matches!(c, ' ' | '\t') && !words.is_empty() {
                    all.push(std::mem::take(&mut words));
                }
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    all.push(words);
    (all, inner)
}

/// What follows a `$`: where that is a command in brackets, it is a part of the word and one of the `inner` commands.
fn dollar(signs: &mut Chars, word: &mut String, inner: &mut Vec<String>) {
    word.push('$');
    if !signs.as_str().starts_with('(') {
        return;
    }
    let mut depth = 0;
    let end = signs.as_str().find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    });
    let (command, rest) = signs.as_str().split_at(end.unwrap_or(signs.as_str().len()));
    word.push_str(command);
    inner.push(command[1..].to_owned());
    *signs = rest.chars();
    word.extend(signs.next()); // the bracket at its end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        commands(text).0.remove(0)
    }

    #[test]
    fn a_command_of_docker() {
        let starts = |text: &str, name: Option<&str>, image: &str| {
            assert_eq!(call(&words(text)), Some(Call::Starts(name.map(str::to_owned), image.into())), "{text}");
        };
        starts("docker run --rm -it -v /x:/x -p 80:80 --name=web node:22 npm run logs", Some("web"), "node:22");
        starts("/usr/local/bin/docker container run -d --name db --network shop -eA=b postgres", Some("db"), "postgres");
        starts("docker --log-level debug create redis", None, "redis");
        starts("docker run --rm -e 'NAME=John Smith' -iw /src node:22 --name x", None, "node:22");
        let talks = |text: &str, all: &[&str]| {
            assert_eq!(call(&words(text)), Some(Call::Talks(all.iter().map(|name| name.to_string()).collect())), "{text}");
        };
        talks("docker exec -it -u root api npm run test", &["api"]);
        talks("docker exec -iu root api sleep 60", &["api"]);
        talks("docker exec -e 'MSG=hello cache' api true", &["api"]);
        talks("docker logs -fn 20 api", &["api"]);
        talks("docker logs -f --tail 20 api", &["api"]);
        talks("docker attach --no-stdin api", &["api"]);
        talks("docker wait one two", &["one", "two"]);
        talks("docker start -a shop-db", &["shop-db"]);
        for other in [
            "docker ps",
            "docker compose up",
            "docker logs",
            "docker --context staging logs -f api",
            "docker -cstaging exec api ls",
            "docker -Hssh://staging logs -f api",
            "docker --config /tmp/staging logs -f api",
            "rg docker run --name x y",
        ] {
            assert_eq!(call(&words(other)), None, "{other}");
        }
    }

    #[test]
    fn the_names_that_a_command_gives() {
        let names = |text: &str| named(text).into_iter().map(|(name, image)| format!("{name} {image}")).collect::<Vec<_>>();
        assert_eq!(names("cd x && docker run -d --rm --name shop-db -e A=b postgres:17 2>&1 | tail -1"), ["shop-db postgres:17"]);
        assert_eq!(names("docker run -d \\\n  --name=\"one\" x; docker container create --name two y"), ["one x", "two y"]);
        assert_eq!(names("ID=$(docker run -d --name three z)\necho $ID"), ["three z"]);
        assert_eq!(
            names("docker run -d --name api --user $(id -u):$(id -g) -v $(pwd):/app -w \"$(pwd)/a\" busybox sleep 9"),
            ["api busybox"]
        );
        assert_eq!(names("ID=\"$(cd $(pwd) && docker run -d --name three z)\"; echo $ID"), ["three z"]);
        assert_eq!(names("if ! timeout 60 sudo -E A=b docker run --name four z; then echo no; fi"), ["four z"]);
        assert_eq!(names("/bin/zsh -lc 'cd /x && docker run -d --name five z'"), ["five z"]);
        for nothing in [
            "docker run node build --name $NAME; other --name six",
            "docker run --name $NAME node",
            "docker run --name x$(date +%s) node",
            "docker run --name",
            "docker run -d --name x -v $(pwd",
            "docker run node app.js --name cache",
            "echo 'docker run --name cache redis'",
            "cat > run.sh << E\ndocker run --name cache redis\nE",
            // On another computer the same name is another container.
            "ssh staging 'docker run -d --name cache redis'",
            "ssh staging docker run -d --name cache redis",
            "ssh staging \"cd /x; docker run -d --name cache redis\"",
            "DOCKER_CONTEXT=staging docker run --name cache redis",
            "export DOCKER_HOST=ssh://staging; docker run --name cache redis",
        ] {
            assert_eq!(names(nothing), [""; 0], "{nothing}");
        }
        assert_eq!(names(&format!("{}docker run --name x y", "$(".repeat(20_000))), [""; 0]); // nobody writes that
    }
}
