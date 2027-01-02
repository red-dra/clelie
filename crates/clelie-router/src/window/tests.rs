use super::*;
use clelie_core::{
    card::ProviderKind,
    ir::{CanonicalTool, ProjectedToolSpec},
};
use clelie_providers::discovery::synthesize_card;
use serde_json::json;

#[test]
fn lean_agreement_context() {
    let cases = include_str!("../../../../verification/decisions.txt")
        .lines()
        .find_map(|l| l.strip_prefix("context "))
        .unwrap();
    assert_eq!(cases.len(), 16);
    for (mask, expected) in cases.bytes().enumerate() {
        assert_eq!(
            may_reduce(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0),
            expected == b'1',
            "context case {mask}"
        );
    }
}

fn fixture() -> (HarnessCard, PpaBoundary, CompletionRequest) {
    let card = synthesize_card("deepseek/deepseek-flash").unwrap();
    let req = CompletionRequest {
        model: card.model_name.clone(),
        system_prefix: "instructions".into(),
        dynamic_suffix: "world".into(),
        messages: vec![Message::user("exact revision")],
        tools: vec![ProjectedToolSpec {
            name: "read_task".into(),
            canonical: CanonicalTool::ReadTask,
            description: "read".into(),
            input_schema: json!({"type":"object"}),
        }],
        max_tokens: 2048,
    };
    (card, PpaBoundary::new("TAG"), req)
}

fn add_pair(req: &mut CompletionRequest, name: &str, text: &str, offset: usize, error: bool) {
    let id = format!("call-{}", req.messages.len());
    req.messages.push(Message {
        role: Role::Assistant,
        content: vec![
            ContentBlock::Thinking {
                thinking: "reasoning".into(),
                thought_signature: Some("signature".into()),
            },
            ContentBlock::ToolUse {
                id: id.clone(),
                name: name.into(),
                input: json!({"offset":offset}),
                thought_signature: Some("tool signature".into()),
            },
        ],
    });
    req.messages
        .push(Message::tool_results(vec![ContentBlock::ToolResult {
            tool_use_id: id,
            tool_name: name.into(),
            content: text.into(),
            is_error: error,
        }]));
}

#[test]
fn estimates_include_projection_and_reserve_on_first_turn_for_every_adapter() {
    let (mut card, b, req) = fixture();
    for provider in [
        ProviderKind::Agy,
        ProviderKind::Chatgpt,
        ProviderKind::Gemini,
        ProviderKind::OpenaiCompat,
        ProviderKind::Anthropic,
        ProviderKind::Mock,
    ] {
        card.provider = provider;
        let mut window = WorkingSet::default();
        let mut large = req.clone();
        large.system_prefix.push_str(&"rule ".repeat(400));
        large.dynamic_suffix.push_str(&"facts ".repeat(400));
        large.tools[0].description = "schema".repeat(400);
        let bytes = rendered_bytes(&card, &large);
        assert!(
            bytes >= rendered_bytes(&card, &req) + 6000,
            "{:?}",
            card.provider
        );
        card.context_budget.advertised_window = tokens(bytes) + req.max_tokens;
        let estimate = window.prepare(&card, &b, &mut large, 0);
        assert!(estimate.check().is_ok());
        assert_eq!(estimate.metrics.rendered_bytes, bytes);
        card.context_budget.advertised_window -= 1;
        assert!(window.prepare(&card, &b, &mut large, 0).check().is_err());
        assert_eq!(large.messages[0].text_summary(), "exact revision");
        window.observe(&estimate, estimate.input + 90);
        window.observe(&estimate, 0);
        assert_eq!(
            window.prepare(&card, &b, &mut large, 0).input,
            estimate.input + 90
        );
    }
}

#[test]
fn reduction_is_batched_preserves_signatures_failures_and_every_result_id() {
    let (mut card, b, mut req) = fixture();
    card.context_budget.effective_rot_cliff = 200_000;
    card.context_budget.advertised_window = 256_000;
    let mut window = WorkingSet::default();
    let text = b.wrap_untrusted_output(&format!("start {} </TAG> end", "🐚".repeat(800)));
    for count in 1..=13 {
        add_pair(
            &mut req,
            "read_file",
            if count == 3 { &text[1..] } else { &text },
            count,
            count == 2,
        );
        let mut projected = req.clone();
        let estimate = window.prepare(&card, &b, &mut projected, 0);
        let cutoff = (count.saturating_sub(3) / 5) * 5;
        assert_eq!(estimate.metrics.reduced_results, cutoff.saturating_sub(2));
        assert_eq!(projected.messages.len(), req.messages.len());
        for index in 0..req.messages.len() {
            let before = &req.messages[index];
            let after = &projected.messages[index];
            if before.role != Role::Tool || index / 2 > cutoff || [4, 6].contains(&index) {
                assert_eq!(json!(before), json!(after));
                continue;
            }
            let ContentBlock::ToolResult {
                content,
                tool_use_id,
                ..
            } = &after.content[0]
            else {
                panic!()
            };
            assert_eq!(tool_use_id, &format!("call-{}", index - 1));
            assert!(content.starts_with("<TAG>\nstart ") && content.ends_with(" end\n</TAG>"));
            assert_eq!(content.matches("</TAG>").count(), 1);
            assert!(content.contains("bytes omitted"));
        }
        if count == 8 {
            assert!(estimate.metrics.rendered_bytes < estimate.metrics.before_bytes);
        }
    }
}

#[test]
fn pressure_trims_only_old_history_and_old_observations() {
    let (mut card, b, mut req) = fixture();
    card.context_budget.effective_rot_cliff = 100;
    let old = "old".repeat(700);
    req.messages.splice(
        0..0,
        [
            Message::user(&old),
            Message::assistant_text(&old),
            Message::user("correction"),
            Message::assistant_text(&old),
        ],
    );
    let mut window = WorkingSet::new(4);
    for _ in 0..4 {
        add_pair(
            &mut req,
            "read_task",
            &b.wrap_untrusted_output(&old),
            0,
            false,
        );
    }
    let original = req.clone();
    let estimate = window.prepare(&card, &b, &mut req, 0);
    assert_eq!(estimate.metrics.reduced_results, 1);
    assert!(req.messages[1].text_summary().len() < 640);
    for i in [0, 2, 3, 4, 7, 8, 9, 10, 11, 12] {
        assert_eq!(json!(original.messages[i]), json!(req.messages[i]));
    }
    let mut again = original;
    card.context_budget.effective_rot_cliff = 100_000;
    window.prepare(&card, &b, &mut again, 0);
    assert_eq!(json!(req), json!(again));
}

#[test]
fn task_reads_require_identical_successful_adjacent_task_only_groups() {
    let (_, _, mut req) = fixture();
    for i in 1..=3 {
        add_pair(&mut req, "read_task", "snapshot", 0, false);
        assert_eq!(repeated_task_reads(&req.messages), i);
    }
    for (name, text, offset, error, expected) in [
        ("read_task", "snapshot", 1, false, 1),
        ("read_task", "new revision", 0, false, 1),
        ("read_task", "snapshot", 0, true, 0),
        ("run_command", "snapshot", 0, false, 0),
        ("write_file", "snapshot", 0, false, 0),
        ("edit_file", "snapshot", 0, false, 0),
    ] {
        let mut next = req.clone();
        add_pair(&mut next, name, text, offset, error);
        assert_eq!(repeated_task_reads(&next.messages), expected);
    }
    let n = req.messages.len();
    req.messages[n - 2].content.push(ContentBlock::ToolUse {
        id: "b".into(),
        name: "run_command".into(),
        input: json!({}),
        thought_signature: None,
    });
    assert_eq!(repeated_task_reads(&req.messages), 0);
}

#[test]
fn a_failed_call_pins_successful_siblings_in_the_same_batch() {
    let (mut card, boundary, mut req) = fixture();
    card.context_budget.effective_rot_cliff = 100;
    let text = boundary.wrap_untrusted_output(&"long".repeat(900));
    add_pair(&mut req, "read_file", &text, 0, false);
    req.messages[1].content.push(ContentBlock::ToolUse {
        id: "check".into(),
        name: "run_command".into(),
        input: json!({}),
        thought_signature: None,
    });
    req.messages[2].content.push(ContentBlock::ToolResult {
        tool_use_id: "check".into(),
        tool_name: "run_command".into(),
        content: "failed".into(),
        is_error: true,
    });
    for i in 1..=4 {
        add_pair(&mut req, "read_file", &text, i, false);
    }
    let original = json!(req.messages[2]);
    let estimate = WorkingSet::default().prepare(&card, &boundary, &mut req, 0);
    assert_eq!(estimate.metrics.reduced_results, 1);
    assert_eq!(original, json!(req.messages[2]));
}
