//! Warm-up sends the local model name and runtime options, never user text.
use eframe::egui;
use orange_dialogue::{Dialogue, Reply};
use std::time::{Duration, Instant};

enum Task {
    List,
    Warm(String, Instant),
}
#[derive(Default)]
pub(crate) struct Model {
    name: String,
    budget: Option<usize>,
    choices: Vec<String>,
    client: Option<Dialogue>,
    task: Option<Task>,
    warmed: Option<(String, Duration, Instant)>,
    error: Option<String>,
}
impl Model {
    #[cfg(windows)]
    pub(crate) fn for_room(rehearsal: &str) -> Self {
        Self {
            name: rehearsal.to_owned(),
            ..Self::default()
        }
    }
    pub fn threads(&self) -> Option<usize> {
        self.budget
            .or_else(orange_dialogue::local_threads)
            .filter(|&n| n != 0)
    }
    pub(super) fn change_budget(&mut self, n: usize) {
        if self.task.is_none() && n <= orange_dialogue::thread_limit() {
            self.budget = Some(n);
            self.warmed = None;
            self.client = None;
            self.error = None;
        }
    }
    pub fn settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let mut n = self.threads().unwrap_or(0);
            ui.label("模型 CPU 线程数");
            if ui
                .add_enabled(
                    self.task.is_none(),
                    egui::DragValue::new(&mut n).range(0..=orange_dialogue::thread_limit()),
                )
                .changed()
            {
                self.change_budget(n);
            }
            if ui
                .add_enabled(
                    self.task.is_none() && n != 0,
                    egui::Button::new("使用服务默认值"),
                )
                .clicked()
            {
                self.change_budget(0);
            }
        });
        ui.weak(
            "0 使用服务默认值。线程过多会与编码抢占资源。调整后请重新预热并试播，开播后本场固定。",
        );
    }
    pub fn name(&self) -> &str {
        self.name.trim()
    }
    pub(crate) fn last_warm(&self) -> Option<(&str, Duration)> {
        let (name, _, at) = self.warmed.as_ref()?;
        (name == self.name() && self.can_ask()).then(|| (name.as_str(), at.elapsed()))
    }
    pub fn can_ask(&self) -> bool {
        let name = self.name();
        self.task.is_none()
            && !name.is_empty()
            && name.len() <= 256
            && !name.chars().any(char::is_control)
            && !name.ends_with(":cloud")
            && !name.ends_with("-cloud")
    }
    fn start(&mut self, task: Task) {
        if self.task.is_some() {
            return;
        }
        self.error = None;
        if self.client.is_none() {
            self.client = Dialogue::configured(self.threads(), || {}).ok();
        }
        let Some(client) = self.client.as_mut() else {
            self.error = Some("无法启动本机模型连接".into());
            return;
        };
        match &task {
            Task::List => client.discover(),
            Task::Warm(name, _) => {
                self.warmed = None;
                client.warm(name);
            }
        }
        self.task = Some(task);
    }
    fn cancel(&mut self) {
        if let Some(client) = &mut self.client {
            client.cancel();
        }
        self.task = None;
        self.error = None;
    }
    fn receive(&mut self, reply: Reply) {
        let Some(task) = self.task.take() else {
            return;
        };
        match (task, reply) {
            (Task::List, Reply::Models(list)) => self.choices = list,
            (Task::Warm(name, at), Reply::Warmed(actual))
                if name == actual && name == self.name() =>
            {
                self.warmed = Some((actual, at.elapsed(), Instant::now()));
            }
            (_, Reply::Error(e)) => self.error = Some(e),
            _ => self.error = Some("模型选择已变化，请重试".into()),
        }
    }
    fn poll(&mut self) {
        if let Some(reply) = self.client.as_ref().and_then(Dialogue::poll) {
            self.receive(reply);
        }
    }
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.poll();
        if self.task.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(threads) = self.threads() {
            ui.weak(format!(
                "本机模型请求使用 {threads} 个 CPU 线程，实际分配取决于模型服务。"
            ));
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.task.is_none(), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .char_limit(256)
                        .hint_text("已安装的 Ollama 模型名称"),
                );
                if ui.button("读取本机模型").clicked() {
                    self.start(Task::List);
                }
                if !self.choices.is_empty() {
                    egui::ComboBox::from_id_salt("local-model")
                        .selected_text("选择模型")
                        .show_ui(ui, |ui| {
                            for name in &self.choices {
                                ui.selectable_value(&mut self.name, name.clone(), name);
                            }
                        });
                }
                if ui
                    .add_enabled(self.can_ask(), egui::Button::new("预热模型"))
                    .clicked()
                {
                    self.start(Task::Warm(self.name().to_owned(), Instant::now()));
                }
            });
            if let Some(task) = &self.task {
                ui.spinner();
                ui.label(match task {
                    Task::List => "读取中…",
                    Task::Warm(..) => "预热中…",
                });
                if ui.button("取消模型请求").clicked() {
                    self.cancel();
                }
                ui.ctx().request_repaint();
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        if let Some((model, time, when)) = &self.warmed
            && model == self.name()
        {
            ui.weak(format!(
                "上次预热耗时 {:.1} 秒，距今 {} 秒。模型可能随内存或服务设置卸载。",
                time.as_secs_f32(),
                when.elapsed().as_secs()
            ));
        }
    }
    #[cfg(test)]
    pub fn warm_test(&mut self, name: &str) -> Duration {
        self.start(Task::List);
        let end = Instant::now() + Duration::from_secs(12);
        while self.task.is_some() {
            self.poll();
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            self.choices.iter().any(|choice| choice == name),
            "local model unavailable"
        );
        self.name = name.into();
        self.start(Task::Warm(name.into(), Instant::now()));
        let end = Instant::now() + Duration::from_secs(190);
        while self.task.is_some() {
            self.poll();
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(self.error.is_none(), "{:?}", self.error);
        self.warmed.as_ref().unwrap().1
    }
}
#[test]
fn warm_receipt_cannot_cross_model_or_cancelled_request() {
    let mut picker = Model::default();
    assert!(!picker.can_ask());
    for name in ["trial:cloud", "alias-cloud", "bad\nname"] {
        picker.name = name.into();
        assert!(!picker.can_ask());
    }
    picker.name = "local".into();
    picker.task = Some(Task::Warm("old".into(), Instant::now()));
    assert!(!picker.can_ask());
    picker.receive(Reply::Warmed("old".into()));
    assert!(picker.warmed.is_none());
    picker.task = Some(Task::Warm("local".into(), Instant::now()));
    picker.cancel();
    picker.receive(Reply::Warmed("local".into()));
    assert!(picker.warmed.is_none());
    picker.task = Some(Task::Warm("local".into(), Instant::now()));
    picker.receive(Reply::Warmed("local".into()));
    assert!(picker.warmed.is_some() && picker.can_ask());
    assert_eq!(picker.last_warm().unwrap().0, "local");
    picker.name = "different".into();
    assert!(picker.last_warm().is_none());
    picker.name = "local".into();
    picker.change_budget(1);
    assert_eq!(picker.threads(), Some(1));
    assert!(picker.warmed.is_none());
    picker.change_budget(0);
    assert_eq!(picker.threads(), None);
    picker.change_budget(usize::MAX);
    assert_eq!(picker.threads(), None);
}
