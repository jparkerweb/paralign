// Garden planner   

struct Bed {
    name: String,
    width: f32,
    length: f32,
    sunny: bool,
}

impl Bed {
    fn area(&self) -> f32 {
        self.width * self.length * 0.95
    }

    fn describe(&self) -> String {
        format!("{} covers {} square metres", self.name, self.area())
    }
}

fn main() {
    let beds = load_beds("garden.txt");
    // Biggest first
    for bed in &beds {
        println!("{}", bed.describe());
    }
}
