use std::path::PathBuf;

use Valinor::state::command_matches;
use Valinor::views::file_explorer::file_explorer_ui::{ExplorerItem, FolderState};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

fn make_tree(depth: usize, breadth: usize, leaf_files: usize, prefix: &str) -> ExplorerItem {
    fn build(path: PathBuf, depth: usize, breadth: usize, leaf_files: usize) -> ExplorerItem {
        if depth == 0 {
            let items = (0..leaf_files)
                .map(|i| ExplorerItem::File {
                    path: path.join(format!("file_{i}.rs")),
                })
                .collect();
            return ExplorerItem::Folder {
                path,
                state: FolderState::Opened(items),
            };
        }

        let mut items = Vec::new();
        for i in 0..breadth {
            items.push(build(
                path.join(format!("dir_{i}")),
                depth - 1,
                breadth,
                leaf_files,
            ));
        }
        for i in 0..leaf_files {
            items.push(ExplorerItem::File {
                path: path.join(format!("file_{i}.rs")),
            });
        }
        ExplorerItem::Folder {
            path,
            state: FolderState::Opened(items),
        }
    }

    build(PathBuf::from(prefix), depth, breadth, leaf_files)
}

fn bench_file_explorer_flatten(c: &mut Criterion) {
    let mut group = c.benchmark_group("file_explorer_flatten");
    for (name, depth, breadth, leaf_files) in
        [("small", 2, 3, 5), ("medium", 3, 4, 8), ("large", 4, 4, 10)]
    {
        let tree = make_tree(depth, breadth, leaf_files, "/proj");
        let root = PathBuf::from("/proj");
        group.bench_with_input(
            BenchmarkId::new("flat", name),
            &tree,
            |b, tree: &ExplorerItem| {
                b.iter(|| tree.flat(0, &root));
            },
        );
    }
    group.finish();
}

fn bench_file_explorer_set_folder_state(c: &mut Criterion) {
    let mut group = c.benchmark_group("file_explorer_set_folder_state");
    let target = PathBuf::from("/proj/dir_1/dir_1/dir_1");

    let base = make_tree(4, 4, 10, "/proj");
    group.bench_function("open_nested_folder", |b| {
        b.iter(|| {
            let mut tree = base.clone();
            tree.set_folder_state(
                &target,
                FolderState::Opened(vec![ExplorerItem::File {
                    path: target.join("new.rs"),
                }]),
            );
            tree
        });
    });
    group.finish();
}

fn bench_command_matches(c: &mut Criterion) {
    let commands = vec![
        "Increase Font Size",
        "Decrease Font Size",
        "Save File",
        "Find",
        "Find in Files",
        "Go To Line",
        "Toggle Comment",
        "Open Folder",
        "Close Tab",
        "Split Panel",
    ];

    c.bench_function("command_matches_hit", |b| {
        b.iter(|| {
            let mut hits = 0usize;
            for cmd in &commands {
                if command_matches(cmd, "fi") {
                    hits += 1;
                }
            }
            hits
        })
    });

    c.bench_function("command_matches_miss", |b| {
        b.iter(|| {
            let mut hits = 0usize;
            for cmd in &commands {
                if command_matches(cmd, "zzzz") {
                    hits += 1;
                }
            }
            hits
        })
    });
}

criterion_group!(
    benches,
    bench_file_explorer_flatten,
    bench_file_explorer_set_folder_state,
    bench_command_matches
);
criterion_main!(benches);
