use serde_json::Value;

/// Whether a click at the cursor landed outside every rofi layer surface owned by `pid`.
/// Returns false when no such surface exists or the input cannot be parsed.
pub fn click_outside(pid: i64, cursor: &str, layers: &str) -> bool {
  let (Ok(cursor), Ok(layers)) = (
    serde_json::from_str::<Value>(cursor),
    serde_json::from_str::<Value>(layers),
  ) else {
    return false;
  };
  let (Some(x), Some(y)) = (cursor["x"].as_f64(), cursor["y"].as_f64()) else {
    return false;
  };
  let surfaces: Vec<&Value> = layers
    .as_object()
    .into_iter()
    .flat_map(|monitors| monitors.values())
    .filter_map(|monitor| monitor["levels"].as_object())
    .flat_map(|levels| levels.values())
    .filter_map(Value::as_array)
    .flatten()
    .filter(|layer| layer["namespace"] == "rofi" && layer["pid"] == pid)
    .collect();
  let inside = |layer: &&Value| {
    let [lx, ly, w, h] = ["x", "y", "w", "h"].map(|key| layer[key].as_f64().unwrap_or(0.0));
    lx <= x && x < lx + w && ly <= y && y < ly + h
  };
  !surfaces.is_empty() && !surfaces.iter().any(inside)
}

#[cfg(test)]
mod tests {
  use super::click_outside;

  const LAYERS: &str = r#"{"eDP-1": {"levels": {"2": [
    {"namespace": "rofi", "pid": 42, "x": 100, "y": 100, "w": 200, "h": 100},
    {"namespace": "waybar", "pid": 7, "x": 0, "y": 0, "w": 1536, "h": 24}]}}}"#;

  #[test]
  fn detects_clicks_inside_and_outside_rofi() {
    assert!(!click_outside(42, r#"{"x": 150, "y": 150}"#, LAYERS));
    assert!(click_outside(42, r#"{"x": 10, "y": 10}"#, LAYERS));
    assert!(click_outside(42, r#"{"x": 300, "y": 150}"#, LAYERS));
  }

  #[test]
  fn missing_surface_or_bad_input_never_closes() {
    assert!(!click_outside(99, r#"{"x": 10, "y": 10}"#, LAYERS));
    assert!(!click_outside(42, "not json", LAYERS));
  }
}
