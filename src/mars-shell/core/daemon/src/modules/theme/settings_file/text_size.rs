use serde_json::{Value, json};

pub struct Step {
    pub factor: f64,
    pub name: &'static str,
}

pub const STEPS: [Step; 5] = [
    Step {
        factor: 0.9,
        name: "Smaller",
    },
    Step {
        factor: 1.0,
        name: "Default",
    },
    Step {
        factor: 1.15,
        name: "Large",
    },
    Step {
        factor: 1.3,
        name: "Larger",
    },
    Step {
        factor: 1.5,
        name: "Largest",
    },
];

const DEFAULT_STEP: usize = 1;
const SAME_FACTOR: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSize(usize);

impl Default for TextSize {
    fn default() -> TextSize {
        TextSize(DEFAULT_STEP)
    }
}

impl TextSize {
    #[must_use]
    pub fn from_factor(factor: f64) -> Option<TextSize> {
        STEPS
            .iter()
            .position(|step| (step.factor - factor).abs() < SAME_FACTOR)
            .map(TextSize)
    }

    #[must_use]
    pub fn factor(self) -> f64 {
        STEPS[self.0].factor
    }

    #[must_use]
    pub fn is_default(self) -> bool {
        self.0 == DEFAULT_STEP
    }

    #[must_use]
    pub fn factors_named() -> String {
        STEPS
            .iter()
            .map(|step| step.factor.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[must_use]
    pub fn state(saved: TextSize, shown: TextSize) -> Value {
        let steps: Vec<Value> = STEPS
            .iter()
            .map(|step| json!({"factor": step.factor, "name": step.name}))
            .collect();
        json!({
            "factor": saved.factor(),
            "shown": shown.factor(),
            "steps": steps,
        })
    }
}
