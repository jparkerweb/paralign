// Garden planner
use std::fmt;

struct Bed {
    name: String,
    width: f32,
    length: f32,
}

impl Bed {
    fn area(&self) -> f32 {
        self.width * self.length
    }

    fn describe(&self) -> String {
        format!("{} is {} square metres", self.name, self.area())
    }
}

fn main() {
    let beds = load_beds("garden.txt");
    for bed in &beds {
        println!("{}", bed.describe());
    }
}
