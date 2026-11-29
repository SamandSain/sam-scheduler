// never the engine's calendar or passes, so a test can enumerate networks and compare all six date
// and float fields with what Schedule writes.
//
// The rules, as the 22.12 release wrote them in its own exports (each also kept by the engine):
// - Work time: a position is the working hours before a time. A start shown for a position is the
//   first working time at it, a finish the last; a bound that is itself a working boundary keeps its
//   civil time (the standard exports in the 270 round-3 receipts: 367 not-started late starts at a period end
//   and 214 early finishes at a period start, all matched by Schedule; fix04b-compat-rule-survey.tsv in
// - Forward: early start is the next start at or after the latest start bound; a later finish bound
//   wins, the early finish being the first time not before it that can hold a finish. Backward
//   mirrors it. Lags count in work time; zero lag keeps the bound's civil time.
// - Constraints bind not-started activities: start constraints forward on a start, finish
//   constraints on a finish (a task's finish bound is the previous working finish of the date), a
//   start milestone holds no finish constraint and a finish milestone no Start On or After/Before.
// - Mandatory Start and Finish override both passes, never before the data date going forward.
// - Backward, two links capping the same working minute keep the finish link's start (GEN5-03
//   A1010), and a zero-duration task takes the finish-side time at a break.
// - As Late As Possible moves early dates as late as the successors' early dates allow (P20); a
//   start-origin successor can place it past its own late finish (q7-alap-link-ss).
// - Total float is finish float (new projects: Finish Float); free float is the smallest gap to a
//   successor's bound, never below 0 and not capped by total float; the project finish when there
//   is no successor; a not-started Mandatory activity has none.
// - A zero-duration task takes one start-type time for its early dates and one finish-type time for
//   its late dates.

/// Working hours `[start, end)` in civil order, `YYYY-MM-DD HH:MM`, whole hours only.
#[derive(Clone, Debug)]
pub struct Hours {
    pub starts: Vec<String>,
    pub ends: Vec<String>,
}

impl Hours {
    /// One hour slot `[h:00, h+1:00)` for each listed hour of each listed day.
    pub fn days(days: &[(&str, &[u32])]) -> Self {
        let (mut starts, mut ends) = (Vec::new(), Vec::new());
        for (day, hours) in days {
            for h in *hours {
                starts.push(format!("{day} {h:02}:00"));
                ends.push(format!("{day} {:02}:00", h + 1));
            }
        }
        Hours { starts, ends }
    }
    /// Monday 19 October to Friday 4 December 2026, `hours` on each weekday except the `closed`
    /// dates, plus `extra` days (a working Saturday): wide enough for every contract network.
    pub fn nov_2026(hours: &[u32], closed: &[&str], extra: &[(&str, &[u32])]) -> Self {
        let mut days: Vec<(String, Vec<u32>)> = Vec::new();
        for (month, monday) in [(10, 19), (10, 26), (11, 2), (11, 9), (11, 16), (11, 23), (11, 30)] {
            for k in 0..5 {
                let (m, d) = if month == 11 && monday + k > 30 { (12, monday + k - 30) } else { (month, monday + k) };
                let day = format!("2026-{m:02}-{d:02}");
                if !closed.contains(&day.as_str()) {
                    days.push((day, hours.to_vec()));
                }
            }
        }
        days.extend(extra.iter().map(|(d, h)| (d.to_string(), h.to_vec())));
        days.sort();
        let listed: Vec<(&str, &[u32])> = days.iter().map(|(d, h)| (d.as_str(), h.as_slice())).collect();
        Self::days(&listed)
    }
    /// Working hours before `t`.
    pub fn pos(&self, t: &str) -> i64 {
        self.starts.iter().filter(|s| s.as_str() < t).count() as i64
    }
    /// The first working time at position `p`.
    pub fn start(&self, p: i64) -> String {
        self.starts[p as usize].clone()
    }
    /// The last working time at position `p`.
    pub fn finish(&self, p: i64) -> String {
        self.ends[p as usize - 1].clone()
    }
    pub fn next_start(&self, t: &str) -> String {
        self.start(self.pos(t))
    }
    pub fn prev_finish(&self, t: &str) -> String {
        self.finish(self.pos(t))
    }
    /// The earliest time not before `t` that can hold a finish: `t` when it ends or starts work.
    pub fn finish_after(&self, t: &str) -> String {
        if self.prev_finish(t) == t { t.into() } else { self.next_start(t) }
    }
    /// The latest time not after `t` that can hold a start: `t` when it starts or ends work.
    pub fn start_before(&self, t: &str) -> String {
        if self.next_start(t) == t { t.into() } else { self.prev_finish(t) }
    }
    /// `lag` working hours from `t`: forward ends as a finish, backward as a start.
    pub fn add(&self, t: &str, lag: i64) -> String {
        match lag {
            0 => t.into(),
            l if l > 0 => self.finish(self.pos(t) + l),
            l => self.start(self.pos(t) + l),
        }
    }
    /// The order compares two event times in: work position, then civil time.
    fn key(&self, t: &str) -> (i64, String) {
        (self.pos(t), t.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Task(i64),
    StartMilestone,
    FinishMilestone,
}
impl Kind {
    pub fn from_name(name: &str, hours: i64) -> Self {
        match name {
            "task_dependent" => Kind::Task(hours),
            "start_milestone" => Kind::StartMilestone,
            "finish_milestone" => Kind::FinishMilestone,
            other => panic!("unmodelled activity type {other}"),
        }
    }
    fn duration(self) -> i64 {
        match self {
            Kind::Task(h) => h,
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Constraint {
    StartOn(String),
    StartOnOrAfter(String),
    StartOnOrBefore(String),
    FinishOn(String),
    FinishOnOrAfter(String),
    FinishOnOrBefore(String),
    MandatoryStart(String),
    MandatoryFinish(String),
    AsLateAsPossible,
}

#[derive(Clone, Debug)]
pub struct Act {
    pub kind: Kind,
    pub constraint: Option<Constraint>,
}
pub fn task(hours: i64) -> Act {
    Act { kind: Kind::Task(hours), constraint: None }
}

#[derive(Clone, Debug)]
pub struct Link {
    pub pred: usize,
    pub succ: usize,
    pub kind: &'static str,
    pub lag: i64,
}
impl Link {
    fn from_start(&self) -> bool {
        self.kind.starts_with('S')
    }
    fn to_start(&self) -> bool {
        self.kind.ends_with('S')
    }
}

/// The six fields Schedule writes, in the order the contract tests list them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub early_start: String,
    pub early_finish: String,
    pub late_start: String,
    pub late_finish: String,
    pub total_float: i64,
    pub free_float: i64,
}
impl Row {
    pub fn fields(&self) -> [(&'static str, String); 6] {
        [
            ("early_start_date", self.early_start.clone()),
            ("early_end_date", self.early_finish.clone()),
            ("late_start_date", self.late_start.clone()),
            ("late_end_date", self.late_finish.clone()),
            ("total_float_hr_cnt", self.total_float.to_string()),
            ("free_float_hr_cnt", self.free_float.to_string()),
        ]
    }
}

fn topological(n: usize, links: &[Link]) -> Vec<usize> {
    let mut order = Vec::new();
    let mut indegree: Vec<usize> = (0..n).map(|i| links.iter().filter(|l| l.succ == i).count()).collect();
    let mut ready: Vec<usize> = (0..n).filter(|i| indegree[*i] == 0).collect();
    while let Some(i) = ready.first().copied() {
        ready.remove(0);
        order.push(i);
        for l in links.iter().filter(|l| l.pred == i) {
            indegree[l.succ] -= 1;
            if indegree[l.succ] == 0 {
                ready.push(l.succ);
            }
        }
    }
    assert_eq!(order.len(), n, "the database takes an acyclic network");
    order
}

fn max(v: &[String]) -> Option<String> {
    v.iter().max().cloned()
}
fn min(v: &[String]) -> Option<String> {
    v.iter().min().cloned()
}

/// Schedule not-started activities on one calendar from `data_date` (also the planned start).
pub fn schedule(cal: &Hours, data_date: &str, acts: &[Act], links: &[Link]) -> Vec<Row> {
    let n = acts.len();
    let order = topological(n, links);
    let (mut es, mut ef) = (vec![String::new(); n], vec![String::new(); n]);
    for &i in &order {
        let a = &acts[i];
        let d = a.kind.duration();
        let mut bs = vec![data_date.to_string()];
        let mut bf = vec![];
        match &a.constraint {
            Some(Constraint::StartOn(t)) => bs.push(t.clone()),
            Some(Constraint::StartOnOrAfter(t)) if a.kind != Kind::FinishMilestone => bs.push(t.clone()),
            Some(Constraint::FinishOn(t) | Constraint::FinishOnOrAfter(t)) => match a.kind {
                Kind::Task(_) => bf.push(cal.prev_finish(t)),
                Kind::FinishMilestone => bf.push(t.clone()),
                Kind::StartMilestone => {}
            },
            _ => {}
        }
        for l in links.iter().filter(|l| l.succ == i) {
            let base = if l.from_start() { &es[l.pred] } else { &ef[l.pred] };
            let b = cal.add(base, l.lag);
            if l.to_start() { bs.push(b) } else { bf.push(b) }
        }
        let all = max(&[bs.clone(), bf.clone()].concat()).unwrap();
        let (mut start, mut finish) = match a.kind {
            Kind::FinishMilestone => {
                let t = cal.finish_after(&all);
                (t.clone(), t)
            }
            Kind::StartMilestone => {
                let t = cal.next_start(&all);
                (t.clone(), t)
            }
            Kind::Task(_) => {
                let mut start = cal.next_start(&max(&bs).unwrap());
                let mut finish = if d > 0 { cal.finish(cal.pos(&start) + d) } else { start.clone() };
                if let Some(bound) = max(&bf) {
                    let f = cal.finish_after(&bound);
                    if cal.key(&f) > cal.key(&finish) {
                        start = if d > 0 { cal.start(cal.pos(&f) - d) } else { f.clone() };
                        finish = f;
                    }
                }
                (start, finish)
            }
        };
        match &a.constraint {
            Some(Constraint::MandatoryStart(t)) => {
                start = cal.next_start(t.max(&data_date.to_string()));
                finish = if d > 0 { cal.finish(cal.pos(&start) + d) } else { start.clone() };
            }
            Some(Constraint::MandatoryFinish(t)) => {
                if d == 0 && matches!(a.kind, Kind::Task(_)) {
                    start = cal.next_start(t.max(&data_date.to_string()));
                    finish = start.clone();
                } else {
                    let f = cal.prev_finish(t);
                    let mut s = if d > 0 { cal.start(cal.pos(&f) - d) } else { f.clone() };
                    let mut f = f;
                    if cal.pos(&s) < cal.pos(data_date) || (a.kind == Kind::FinishMilestone && s.as_str() < data_date) {
                        s = if a.kind == Kind::FinishMilestone { cal.finish_after(data_date) } else { cal.next_start(data_date) };
                        f = if d > 0 { cal.finish(cal.pos(&s) + d) } else { s.clone() };
                    }
                    start = s;
                    finish = f;
                }
            }
            _ => {}
        }
        es[i] = start;
        ef[i] = finish;
    }
    let project_finish = max(&ef).unwrap();
    let (mut ls, mut lf) = (vec![String::new(); n], vec![String::new(); n]);
    for &i in order.iter().rev() {
        let a = &acts[i];
        let d = a.kind.duration();
        let mut bf = vec![project_finish.clone()];
        let mut bs = vec![];
        for l in links.iter().filter(|l| l.pred == i) {
            let base = if l.to_start() { &ls[l.succ] } else { &lf[l.succ] };
            let b = cal.add(base, -l.lag);
            if l.from_start() { bs.push(b) } else { bf.push(b) }
        }
        let start_link_bound = min(&bs);
        let finish_link_bound = min(&bf[1..]);
        match &a.constraint {
            Some(Constraint::StartOn(t)) if a.kind != Kind::FinishMilestone => {
                bs.push(if d == 0 { cal.prev_finish(t) } else { cal.next_start(t) })
            }
            Some(Constraint::StartOnOrBefore(t)) if a.kind != Kind::FinishMilestone => bs.push(cal.next_start(t)),
            Some(Constraint::FinishOn(t) | Constraint::FinishOnOrBefore(t)) if a.kind != Kind::StartMilestone => {
                bf.push(t.clone())
            }
            _ => {}
        }
        let all = min(&[bs.clone(), bf.clone()].concat()).unwrap();
        let (mut start, mut finish) = match a.kind {
            Kind::FinishMilestone => {
                let t = cal.prev_finish(&all);
                (t.clone(), t)
            }
            Kind::StartMilestone => {
                let t = cal.start_before(&all);
                (t.clone(), t)
            }
            Kind::Task(_) => {
                let late_finish = min(&bf).unwrap();
                let mut finish = cal.prev_finish(&late_finish);
                let mut start = if d > 0 { cal.start(cal.pos(&finish) - d) } else { finish.clone() };
                if let Some(bound) = min(&bs) {
                    let t = if d == 0 { cal.prev_finish(&bound) } else { cal.start_before(&bound) };
                    // Both links capping the same working minute keep the finish link's start
                    // (GEN5-03 A1010).
                    let tied = d > 0
                        && start_link_bound.as_ref() == Some(&bound)
                        && finish_link_bound.as_ref() == Some(&late_finish)
                        && cal.pos(&t) == cal.pos(&start);
                    if cal.key(&t) < cal.key(&start) && !tied {
                        finish = if d > 0 { cal.finish(cal.pos(&t) + d) } else { t.clone() };
                        start = t;
                    }
                }
                (start, finish)
            }
        };
        match &a.constraint {
            Some(Constraint::MandatoryStart(t)) => {
                let mut s = cal.next_start(t);
                if a.kind == Kind::Task(0) {
                    s = cal.prev_finish(&s);
                }
                finish = if d > 0 { cal.finish(cal.pos(&s) + d) } else { s.clone() };
                start = s;
            }
            Some(Constraint::MandatoryFinish(t)) => {
                finish = cal.prev_finish(t);
                start = if d > 0 { cal.start(cal.pos(&finish) - d) } else { finish.clone() };
            }
            _ => {}
        }
        ls[i] = start;
        lf[i] = finish;
    }
    // As Late As Possible, latest activity first.
    for &i in order.iter().rev() {
        let a = &acts[i];
        if a.constraint != Some(Constraint::AsLateAsPossible) {
            continue;
        }
        let d = a.kind.duration();
        let succs: Vec<&Link> = links.iter().filter(|l| l.pred == i).collect();
        let mut bf = if succs.is_empty() { vec![lf[i].clone()] } else { vec![] };
        let mut bs = vec![];
        for l in &succs {
            let base = if l.to_start() { &es[l.succ] } else { &ef[l.succ] };
            let b = cal.add(base, -l.lag);
            if l.from_start() { bs.push(b) } else { bf.push(b) }
        }
        let start_only = bf.is_empty() && !bs.is_empty();
        let mut finish = cal.prev_finish(&min(&bf).unwrap_or(lf[i].clone()));
        let mut start = if d > 0 { cal.start(cal.pos(&finish) - d) } else { finish.clone() };
        if let Some(bound) = min(&bs) {
            let mut t = cal.start_before(&bound);
            if start_only {
                t = cal.next_start(&t);
            }
            if start_only || cal.key(&t) < cal.key(&start) {
                finish = if d > 0 { cal.finish(cal.pos(&t) + d) } else { t.clone() };
                start = t;
            }
        }
        if a.kind == Kind::Task(0) {
            start = cal.next_start(&start);
            finish = start.clone();
        }
        if cal.pos(&start) > cal.pos(&es[i]) {
            es[i] = start;
            ef[i] = finish;
        }
    }
    (0..n)
.map(|i| {
            let mandatory = matches!(acts[i].constraint, Some(Constraint::MandatoryStart(_) | Constraint::MandatoryFinish(_)));
            let mut room: Vec<i64> = links
.iter()
.filter(|l| l.pred == i)
.map(|l| {
                    let base = if l.to_start() { &es[l.succ] } else { &ef[l.succ] };
                    let own = if l.from_start() { &es[i] } else { &ef[i] };
                    cal.pos(&cal.add(base, -l.lag)) - cal.pos(own)
                })
.collect();
            if room.is_empty() {
                room.push(cal.pos(&project_finish) - cal.pos(&ef[i]));
            }
            let free = if mandatory { 0 } else { room.into_iter().min().unwrap().max(0) };
            Row {
                early_start: es[i].clone(),
                early_finish: ef[i].clone(),
                late_start: ls[i].clone(),
                late_finish: lf[i].clone(),
                total_float: cal.pos(&lf[i]) - cal.pos(&ef[i]),
                free_float: free,
            }
        })
.collect()
}
