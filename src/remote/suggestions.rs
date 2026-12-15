/// Search only the active checkout, including untracked but non-ignored files.
pub(crate) fn file_choices(cwd: &str, query: &str) -> Vec<String> {
    let root = std::path::Path::new(cwd);
    let output = std::process::Command::new("git")
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ])
        .current_dir(root)
        .output();
    let mut paths = std::collections::BTreeSet::new();
    if let Some(output) = output.ok().filter(|output| output.status.success()) {
        for path in output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            let path = String::from_utf8_lossy(path).into_owned();
            if root.join(&path).is_file() {
                paths.insert(path);
            }
        }
    } else {
        // Ordinary directories also support completion. Do not follow directory
        // symlinks, which may escape the checkout or form cycles.
        let mut directories = vec![std::path::PathBuf::new()];
        while let Some(directory) = directories.pop() {
            let Ok(entries) = fs_err::read_dir(root.join(&directory)) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let name = entry.file_name();
                if name.to_string_lossy().starts_with('.') {
                    continue;
                }
                let relative = directory.join(name);
                if kind.is_dir() {
                    directories.push(relative);
                } else if kind.is_file() {
                    paths.insert(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    // Keep directory completion available alongside recursive filename lookup.
    for path in paths.clone() {
        let mut parent = std::path::Path::new(&path).parent();
        while let Some(directory) = parent.filter(|p| !p.as_os_str().is_empty()) {
            paths.insert(format!("{}/", directory.to_string_lossy()));
            parent = directory.parent();
        }
    }
    let mut matches = paths
        .into_iter()
        .filter_map(|path| {
            let name = path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&path);
            let score = crate::launcher::fuzzy_score(query, name, "", "")
                .map(|score| score + 200)
                .or_else(|| crate::launcher::fuzzy_score(query, &path, "", ""))?;
            Some((score, path))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|(a_score, a), (b_score, b)| b_score.cmp(a_score).then_with(|| a.cmp(b)));
    matches.into_iter().take(8).map(|(_, path)| path).collect()
}
