use std::collections::HashMap;

pub fn default_packs() -> HashMap<&'static str, Vec<&'static str>> {
    let mut packs = HashMap::new();
    packs.insert("node", vec![".env", ".env.local"]);
    packs.insert("python", vec![".env", ".env.local"]);
    packs
}
