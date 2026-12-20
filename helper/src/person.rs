use std::path::Path;

use solanum_common::privilege::Caller;

const CLEAN: [&str; 5] = [
    "env",
    "-i",
    "LC_ALL=C.UTF-8",
    "LANGUAGE=",
    "PATH=/usr/local/bin:/usr/bin:/bin",
];

pub fn of(caller: &Caller) -> Option<&Caller> {
    let someone = caller.uid != 0 && !caller.name.is_empty();
    (someone && caller.home != Path::new("")).then_some(caller)
}

pub fn line(person: Option<&Caller>, command: &[&str]) -> Vec<String> {
    let mut line: Vec<String> = Vec::new();
    if let Some(person) = person {
        line.extend(["runuser", "-u", &person.name, "--"].map(str::to_string));
    }
    line.extend(CLEAN.map(str::to_string));
    match person {
        Some(person) => line.extend([
            format!("HOME={}", person.home.display()),
            format!("USER={}", person.name),
        ]),
        None => line.push("HOME=/root".to_string()),
    }
    line.extend(command.iter().map(|word| word.to_string()));
    line
}
