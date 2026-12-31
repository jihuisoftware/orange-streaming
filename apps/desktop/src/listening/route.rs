//! Session-local Mac playback selection. The numeric HAL object may be
//! recycled. A name is for display only, even when there is just one match.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Endpoint {
    pub id: u32,
    pub uid: String,
    pub name: String,
}

impl Endpoint {
    pub fn key(&self) -> String {
        format!("{}:{}", self.id, self.uid)
    }
    pub fn matches(&self, actual: u32, uid: &str, default: Option<u32>) -> bool {
        actual == self.id && uid == self.uid && default.is_none_or(|id| id == self.id)
    }
}

pub(super) fn choices(outputs: &[Endpoint]) -> Vec<(String, String)> {
    outputs
        .iter()
        .map(|p| {
            let label = if outputs
                .iter()
                .any(|other| other.id != p.id && other.name == p.name)
            {
                format!("{} · #{}", p.name, p.id)
            } else {
                p.name.clone()
            };
            (p.key(), label)
        })
        .collect()
}

pub(super) fn select(
    outputs: Vec<Endpoint>,
    wanted: &str,
    default: Option<u32>,
) -> Option<Endpoint> {
    let mut matches = outputs.into_iter().filter(|p| {
        if wanted.is_empty() {
            Some(p.id) == default
        } else {
            p.key() == wanted
        }
    });
    let endpoint = matches.next()?;
    matches.next().is_none().then_some(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn port(id: u32, uid: &str) -> Endpoint {
        Endpoint {
            id,
            uid: uid.into(),
            name: "耳机".into(),
        }
    }
    #[test]
    fn output_choice_never_falls_back_by_label_or_recycled_number() {
        let devices = || vec![port(3, "A"), port(5, "USB:2")];
        let list = choices(&devices());
        assert_ne!(list[0].1, list[1].1);
        assert!(!list[1].1.contains("USB:2"));
        let wanted = &list[1].0;
        assert_eq!(select(devices(), wanted, Some(3)), Some(port(5, "USB:2")));
        assert_eq!(select(devices(), wanted, None), Some(port(5, "USB:2")));
        assert_eq!(select(devices(), "", Some(3)), Some(port(3, "A")));
        assert_eq!(select(devices(), "", None), None);
        assert_eq!(select(vec![port(5, "other")], wanted, Some(5)), None);
        assert_eq!(select(vec![port(6, "USB:2")], wanted, Some(6)), None);
        assert_eq!(
            select(vec![port(5, "USB:2"), port(5, "USB:2")], wanted, None),
            None
        );
    }
    #[test]
    fn a_failed_or_empty_refresh_keeps_the_selected_monitor() {
        use super::super::{Devices, Prefs, Settings};
        use std::sync::mpsc;
        let chosen = port(7, "old");
        let prefs = Prefs {
            device: chosen.key(),
            label: chosen.name.clone(),
            ..Default::default()
        };
        let mut settings = Settings::new(prefs.clone());
        settings.scanned = true;
        settings.devices = choices(&[chosen]);
        let ctx = eframe::egui::Context::default();
        for (response, failed) in [
            (Ok(choices(&[port(7, "replacement")])), false),
            (Err("设备列表不可用".to_string()), true),
            (Ok(Devices::new()), false),
        ] {
            let (tx, rx) = mpsc::channel();
            tx.send(response).unwrap();
            settings.reading = Some(rx);
            let output = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| settings.controls(ui));
            });
            assert!(settings.reading.is_none());
            assert!(settings.prefs == prefs);
            assert_eq!(!settings.error.is_empty(), failed);
            if failed {
                assert!(settings.devices.is_empty());
            } else {
                assert!(output.shapes.iter().any(|s|
                    matches!(&s.shape,eframe::egui::Shape::Text(t) if t.galley.job.text.contains("未找到所选播放设备"))
                ));
            }
        }
    }

    #[test]
    fn explicit_selection_checks_the_unit_even_when_the_default_changes() {
        let target = port(7, "B");
        assert!(target.matches(7, "B", None));
        assert!(target.matches(7, "B", Some(7)));
        assert!(!target.matches(7, "B", Some(8)));
        assert!(!target.matches(8, "B", None));
        assert!(!target.matches(7, "replacement", None));
    }
}
