pub use orange_dialogue::{Dialogue, Exchange, Reply};
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{Progress, Speech};
    use std::time::Instant;

    fn wait(chat: &Dialogue) -> Reply {
        let deadline = Instant::now() + Duration::from_secs(190);
        loop {
            if let Some(reply) = chat.poll() {
                if let Reply::Error(e) = reply {
                    panic!("local chat: {e}");
                }
                return reply;
            }
            assert!(Instant::now() < deadline, "local dialogue timed out");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    #[ignore = "requires a local Chinese-capable Ollama model, Windows Mandarin voice and audio device"]
    fn real_model_recalls_previous_spoken_turn() {
        let mut chat = Dialogue::open().unwrap();
        chat.discover();
        let Reply::Models(models) = wait(&chat) else {
            panic!("no models");
        };
        let model = std::env::var("ORANGE_TEST_LOCAL_MODEL").unwrap_or_else(|_| models[0].clone());
        assert!(models.contains(&model));
        let question = "请记住我今天的代号是蓝桃七号，只回答收到。";
        chat.ask(&model, "小橘", &[], question);
        let Reply::Answer(first) = wait(&chat) else {
            panic!("no first answer");
        };
        let voice = Speech::with_monitor_muted(true);
        voice.speak(&first).unwrap();
        let deadline = Instant::now() + Duration::from_secs(70);
        let mut articulated = false;
        'played: loop {
            for event in voice.updates() {
                match event {
                    Progress::Playing { mouth, .. } => articulated |= mouth > 5,
                    Progress::Finished => break 'played,
                    Progress::Failed(e) => panic!("spoken answer: {e}"),
                }
            }
            assert!(Instant::now() < deadline, "spoken reply did not finish");
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(articulated, "spoken reply did not drive the character");
        let history = [Exchange {
            question: question.into(),
            answer: first,
        }];
        chat.ask(
            &model,
            "小橘",
            &history,
            "我刚才告诉你的代号是什么？只说代号。",
        );
        let Reply::Answer(answer) = wait(&chat) else {
            panic!("no second answer");
        };
        assert!(
            answer.contains("蓝桃七号"),
            "unexpected follow-up: {answer}"
        );
        eprintln!("{model}: {}", answer);
    }
}
