use super::*;

/// The files of `data/<ns>/<kind>/` of every namespace, by `ns:path`, less
/// those a pack's filter hides (`overlay.hides`).
pub(super) fn load_kind(
    data: &Path,
    kind: &str,
    out: &mut HashMap<String, Value>,
    overlay: &PackOverlay,
) -> io::Result<()> {
    for ns in crate::json_folder::namespaces(data) {
        load_dir(
            &data.join(&ns).join(kind),
            &ns,
            "",
            out,
            kind == "enchantment",
            |name| !overlay.hides(&ns, &format!("{kind}/{name}.json")),
        )?;
    }
    Ok(())
}

/// IDs available for loot binding after the resource stack is applied. The
/// prepared bundle or export can establish a known registry even when empty.
/// Pack definitions need a JSON object here; the generator decodes their fields.
pub(super) fn worldgen_ids(
    root: &Path,
    overlay: &PackOverlay,
    kind: &str,
    bundle: &str,
    mut ids: Option<HashSet<String>>,
) -> io::Result<Option<HashSet<String>>> {
    match fs::read(root.join("worldgen").join(bundle)) {
        Ok(bytes) => {
            let prepared: HashMap<String, serde::de::IgnoredAny> = serde_json::from_slice(&bytes)?;
            ids.get_or_insert_with(HashSet::new)
                .extend(prepared.into_keys());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if let Some(ids) = &mut ids {
        ids.retain(|id| !overlay.hides_id(kind, id));
    }
    let accepts = |id: &str, bytes: &[u8]| {
        horizon_core::identifier::Identifier::parse_namespaced(id).is_some()
            && serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
                value.is_object()
                    && (kind != "worldgen/biome" || overlay.conditions.allows_id(&value, kind, id))
            })
    };
    let data = root.join("data");
    for ns in crate::json_folder::namespaces(&data) {
        let Ok(folder) = crate::json_folder::read(&data.join(&ns).join(kind)) else {
            continue;
        };
        for file in &folder.files {
            let ids = ids.get_or_insert_with(HashSet::new);
            let id = format!("{ns}:{}", file.name);
            if overlay.hides_id(kind, &id) {
                continue;
            }
            if file.bytes().is_ok_and(|bytes| accepts(&id, bytes)) {
                ids.insert(id);
            } else {
                ids.remove(&id);
            }
        }
    }
    for (id, files) in overlay.kind(kind) {
        let ids = ids.get_or_insert_with(HashSet::new);
        // A malformed winning file still shadows the prepared resource and
        // every lower pack's definition of this ID.
        if accepts(id, PackOverlay::top(files)) {
            ids.insert(id.to_owned());
        } else {
            ids.remove(id);
        }
    }
    Ok(ids)
}

/// Every file's path, size and modification time under `dir`, in name order.
pub(super) fn hash_files(dir: &Path, hasher: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            hash_files(&path, hasher);
        } else {
            path.hash(hasher);
            meta.len().hash(hasher);
            meta.modified().ok().hash(hasher);
        }
    }
}

pub(super) fn load_dir(
    dir: &Path,
    namespace: &str,
    prefix: &str,
    out: &mut HashMap<String, Value>,
    enchantment: bool,
    keep: impl Fn(&str) -> bool,
) -> io::Result<()> {
    // Through `json_folder`: a load holding the folder (the recipes, read by
    // the item tables, the recipe book and the server's sync too) shares one
    // read of it.
    let Ok(folder) = crate::json_folder::read(dir) else {
        return Ok(());
    };
    for file in folder.files.iter().filter(|file| keep(&file.name)) {
        let bytes = file.bytes()?;
        let value = if enchantment {
            let Some(value) = crate::json_folder::enchantment_definition(
                bytes,
                &dir.join(format!("{}.json", file.name)),
            ) else {
                continue;
            };
            value
        } else {
            serde_json::from_slice(bytes)?
        };
        out.insert(format!("{namespace}:{prefix}{}", file.name), value);
    }
    Ok(())
}
