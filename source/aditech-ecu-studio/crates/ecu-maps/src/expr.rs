//! Tiny formula language for converting raw values: numbers, X, + - * / ^ and parentheses.
//! (TunerPro writes conversions as formulas such as `X*0.75-40`.)

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Num(f64),
    X,
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
}

/// A parsed formula of one variable, X.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    root: Node,
    pub text: String,
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn sum(&mut self) -> Option<Node> {
        let mut l = self.product()?;
        while let Some(c @ (b'+' | b'-')) = self.peek() {
            self.i += 1;
            l = Node::Bin(c as char, Box::new(l), Box::new(self.product()?));
        }
        Some(l)
    }
    fn product(&mut self) -> Option<Node> {
        let mut l = self.power()?;
        while let Some(c @ (b'*' | b'/')) = self.peek() {
            self.i += 1;
            l = Node::Bin(c as char, Box::new(l), Box::new(self.power()?));
        }
        Some(l)
    }
    fn power(&mut self) -> Option<Node> {
        let b = self.unary()?;
        if self.peek() == Some(b'^') {
            self.i += 1;
            return Some(Node::Bin('^', Box::new(b), Box::new(self.power()?)));
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<Node> {
        match self.peek()? {
            b'-' => {
                self.i += 1;
                Some(Node::Neg(Box::new(self.unary()?)))
            }
            b'+' => {
                self.i += 1;
                self.unary()
            }
            b'(' => {
                self.i += 1;
                let n = self.sum()?;
                (self.peek() == Some(b')')).then(|| self.i += 1)?;
                Some(n)
            }
            b'X' | b'x' => {
                self.i += 1;
                Some(Node::X)
            }
            c if c.is_ascii_digit() || c == b'.' => {
                let st = self.i;
                while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.' || ((self.s[self.i] == b'e' || self.s[self.i] == b'E') && self.i + 1 < self.s.len())) {
                    if matches!(self.s[self.i], b'e' | b'E') && matches!(self.s.get(self.i + 1), Some(b'-' | b'+')) {
                        self.i += 1;
                    }
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[st..self.i]).ok()?.parse().ok().map(Node::Num)
            }
            _ => None,
        }
    }
}

fn eval(n: &Node, x: f64) -> f64 {
    match n {
        Node::Num(v) => *v,
        Node::X => x,
        Node::Neg(a) => -eval(a, x),
        Node::Bin(op, a, b) => {
            let (a, b) = (eval(a, x), eval(b, x));
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                _ => a.powf(b),
            }
        }
    }
}

impl Expr {
    /// Parses a formula. Returns None for anything outside the supported language.
    pub fn parse(text: &str) -> Option<Expr> {
        let mut p = P { s: text.as_bytes(), i: 0 };
        let root = p.sum()?;
        (p.peek().is_none()).then(|| Expr { root, text: text.trim().to_string() })
    }

    pub fn eval(&self, x: f64) -> f64 {
        eval(&self.root, x)
    }

    /// (factor, offset) when the formula is a straight line `factor*X + offset`.
    pub fn linear(&self) -> Option<(f64, f64)> {
        let b = self.eval(0.0);
        let a = self.eval(1.0) - b;
        if !a.is_finite() || !b.is_finite() || a == 0.0 {
            return None;
        }
        for x in [2.0, 7.0, 100.0, 1000.0, 65535.0, -3.0] {
            let want = a * x + b;
            let got = self.eval(x);
            if (got - want).abs() > 1e-9 * want.abs().max(1.0) {
                return None;
            }
        }
        Some((a, b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas() {
        let e = Expr::parse("X*0.75-40").unwrap();
        assert_eq!(e.eval(100.0), 35.0);
        assert_eq!(e.linear(), Some((0.75, -40.0)));
        assert_eq!(Expr::parse("(X-40)/2").unwrap().linear(), Some((0.5, -20.0)));
        assert_eq!(Expr::parse("-x + 1e2").unwrap().eval(1.0), 99.0);
        assert!(Expr::parse("X^2").unwrap().linear().is_none());
        assert_eq!(Expr::parse("2^3^2").unwrap().eval(0.0), 512.0);
        assert!(Expr::parse("X*").is_none());
        assert!(Expr::parse("sin(X)").is_none());
    }
}
