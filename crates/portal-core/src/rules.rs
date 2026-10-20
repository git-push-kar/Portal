use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rule {
    pub rule_id: i64,
    pub name: String,
    pub enabled: bool,
    pub match_json: String,
    pub action_json: String,
    pub priority: i64,
}

impl Rule {
    pub fn active(&self) -> bool {
        self.enabled
    }

    pub fn sorted(mut rules: Vec<Rule>) -> Vec<Rule> {
        rules.sort_by_key(|rule| (rule.priority, rule.rule_id));
        rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: i64, enabled: bool, priority: i64) -> Rule {
        Rule {
            rule_id: id,
            name: format!("rule-{id}"),
            enabled,
            match_json: "{}".into(),
            action_json: "{}".into(),
            priority,
        }
    }

    #[test]
    fn inactive_rules_are_not_active() {
        assert!(!rule(1, false, 100).active());
        assert!(rule(2, true, 100).active());
    }

    #[test]
    fn rules_are_sorted_by_priority_then_id() {
        let sorted = Rule::sorted(vec![
            rule(3, true, 200),
            rule(1, true, 100),
            rule(2, true, 100),
        ]);
        assert_eq!(
            sorted.into_iter().map(|r| r.rule_id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }
}
