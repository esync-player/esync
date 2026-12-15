//! Try the "fix album after a CD rip" logic on a copy of an album, without
//! the app: `cargo run -p rbsync_core --example heal_rip -- <library> <folder> [<set-aside dir>]`.
//! With a set-aside folder it applies the fix (to the copy); without, it
//! only prints the plan.

use rbsync_core::library::LibraryDb;
use rbsync_core::rip;
use std::path::PathBuf;

fn main() -> rbsync_core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(&args[0]);
    let folder = args[1].clone();
    let dbdir = std::env::temp_dir().join(format!("heal-rip-{}", std::process::id()));
    std::fs::create_dir_all(&dbdir)?;
    let mut db = LibraryDb::open(&dbdir.join("library.db"))?;
    let (all, _) = db.refresh(&root, &|_, _| {})?;
    let songs: Vec<_> = all
        .iter()
        .filter(|t| t.rel.rsplit_once('/').map(|(d, _)| d) == Some(folder.as_str()))
        .cloned()
        .collect();
    let view = rip::gather(&root, &folder, songs, db.orphans_in(&folder)?);
    let plan = rip::plan(&view);
    println!("{}", serde_json::to_string_pretty(&plan).unwrap());
    let Some(aside) = args.get(2).map(PathBuf::from) else {
        return Ok(());
    };
    let files = rip::apply_files(&root, &aside, &plan, &all)?;
    println!(
        "set aside {:?}, wrote {}, cover {}, skipped {:?}",
        files.set_aside,
        files.written.len(),
        files.cover_made,
        files.skipped
    );
    db.forget(&files.set_aside)?;
    db.reindex(&root, &files.written)?;
    let index = db.load()?;
    let moves: Vec<_> = plan
        .songs
        .iter()
        .filter_map(|s| {
            s.to.clone().map(|to| rbsync_core::organize::Move {
                from: s.rel.clone(),
                to,
            })
        })
        .collect();
    let (moves, stuck) = rbsync_core::standard::order_moves(moves);
    let r = rbsync_core::organize::apply(db.conn_mut(), &root, &index, &moves, "test")?;
    println!(
        "renamed {}, stuck {:?}, skipped {:?}",
        r.moved.len(),
        stuck,
        r.skipped
    );
    let pairs: Vec<(String, String)> = r
        .moved
        .iter()
        .map(|m| (m.from.clone(), m.to.clone()))
        .collect();
    db.rename_rels(&pairs)?;
    println!(
        "playlists {:?}",
        rip::rewrite_playlists(&root, &aside, &plan)
    );
    let after = rip::plan(&rip::gather(
        &root,
        &folder,
        db.load()?
            .into_iter()
            .filter(|t| t.rel.starts_with(&format!("{folder}/")))
            .collect(),
        vec![],
    ));
    println!(
        "second look: blockers {:?}, work left {}",
        after.blockers,
        after.has_work()
    );
    if after.has_work() {
        println!("{}", serde_json::to_string_pretty(&after).unwrap());
    }
    Ok(())
}
