//! The ready models that come with Meshora: scripts to build as they are or to start from.
//! They are the files of `examples/`, with no brands in them, under the same license as the engine.

pub struct Model {
    pub name: &'static str,
    pub group: &'static str,
    pub script: &'static str,
}

impl Model {
    /// First comment of the script: what it is and how big.
    pub fn about(&self) -> String {
        let l: Vec<&str> = self.script.lines().take_while(|l| l.starts_with("//")).map(|l| l[2..].trim()).collect();
        let s = l.join(" ");
        s.split_once(". ").map_or(s.trim_end_matches('.').to_string(), |(a, _)| a.to_string())
    }
}

macro_rules! models {
    ($($group:literal: $($name:literal $path:literal),+;)+) => {
        &[$($(Model { name: $name, group: $group, script: include_str!(concat!("../examples/", $path, $name, ".meshora")) }),+),+]
    };
}

pub const MODELS: &[Model] = models! {
    "street": "apartment_block" "library/", "arcade_building" "library/", "car_crossover" "library/", "car_hatchback" "library/", "car_minivan" "library/", "car_sedan" "library/", "house" "library/", "lantern_post" "library/", "park_bench" "library/", "pickup_truck" "library/", "plane_tree" "library/", "street_bin" "library/", "street_lamp" "library/", "tower" "library/";
    "furniture": "bed" "library/", "bookshelf" "library/", "cabinet" "library/", "coffee_table" "library/", "desk" "", "drawer_desk" "library/", "floor_lamp" "library/", "gaming_chair" "", "long_table" "library/", "lounge_sofa" "library/", "pc_table" "library/", "sofa" "", "standing_desk" "library/", "table" "", "tv_bench" "library/";
    "electronics": "case_fans" "library/", "controller" "", "desk_mat" "library/", "gaming_pc" "library/", "headset_stand" "library/", "keyboard" "library/", "monitor_24" "library/", "monitor_27" "library/", "monitor_ultrawide" "library/", "pc_case" "library/", "power_supply" "library/", "television" "library/";
    "shop": "display_plinth" "library/", "display_shelving" "library/", "drinks_cooler" "library/", "fridge" "library/", "glass_door" "library/", "glass_partition" "library/", "glass_rack" "library/", "linear_light" "library/", "pole_shelves" "library/", "shop_counter" "library/", "steel_door" "library/", "track_spotlight" "library/";
    "props": "axe" "library/", "crate_barrel" "library/", "sandbags" "", "shield" "library/", "sword" "library/";
    "learn": "edges" "", "gear_train" "", "materials" "", "shapes" "";
};

pub fn find(name: &str) -> Option<&'static Model> {
    let n = name.trim().trim_end_matches(".meshora");
    MODELS.iter().find(|m| m.name == n)
}

/// One line per model, by group.
pub fn list() -> String {
    let mut out = String::new();
    let mut group = "";
    for m in MODELS {
        if m.group != group {
            group = m.group;
            out.push_str(&format!("{group}\n"));
        }
        out.push_str(&format!("  {:18} {}\n", m.name, m.about()));
    }
    out
}

/// The script of a model, or an error that names close ones.
pub fn script(name: &str) -> Result<&'static str, String> {
    if let Some(m) = find(name) {
        return Ok(m.script);
    }
    let near: Vec<&str> = MODELS.iter().map(|m| m.name).filter(|n| name.split(['_', ' ', '-']).any(|w| w.len() > 2 && n.contains(w))).collect();
    Err(format!("no ready model '{name}'{}", if near.is_empty() { "; `meshora library` lists them".into() } else { format!("; did you mean {}?", near.join(", ")) }))
}
