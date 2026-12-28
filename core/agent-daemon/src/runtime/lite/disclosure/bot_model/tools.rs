//! The ordered list describes a possible future delegation. It never serves
//! as approval for any individual computation, including the first one.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Tools<'a>(pub(super) &'a [Value]);

impl<'a> Tools<'a> {
    pub(super) fn check(source: &'a Value, draft: bool) -> Result<Self> {
        let tools: &[Value] = match source.get("tools") {
            None if draft => &[],
            Some(Value::Array(v)) => v,
            _ => return Err(DENIED),
        };
        if tools.len() > 4
            || tools.iter().enumerate().any(|(i, name)| {
                !matches!(
                    name.as_str(),
                    Some("calculate" | "text_stats" | "group_items" | "tool_search")
                ) || tools[..i].contains(name)
            })
        {
            return Err(DENIED);
        }
        Ok(Self(tools))
    }

    pub(super) fn boundary(self) -> Value {
        let mut shape = boundary();
        shape["tools"] = Value::Array(self.0.to_vec());
        shape
    }

    pub(super) fn limit(self, trial: bool) -> u64 {
        if trial || self.0.is_empty() {
            1
        } else {
            6
        }
    }

    pub(super) fn calls(self, trial: bool) -> Result<Text> {
        word(if self.limit(trial) == 1 {
            "bot.model.one"
        } else {
            "bot.model.shared"
        })
    }

    pub(super) fn display(self, trial: bool) -> Result<Text> {
        if self.0.is_empty() {
            return word("none");
        }
        let names = self
            .0
            .iter()
            .map(text)
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        words(
            if trial {
                "bot.model.plannedTools"
            } else {
                "bot.model.perUse"
            },
            &[&names],
        )
    }
}
