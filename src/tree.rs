//! Arranges processes into the hierarchy that the treemap draws.

use crate::process::{Process, ProcessId};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    Name,
    Parent,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    WorkingSet,
    Commit,
    Cpu,
}

impl Metric {
    pub fn of(self, process: &Process) -> u64 {
        match self {
            Metric::WorkingSet => process.private_working_set,
            Metric::Commit => process.commit,
            Metric::Cpu => process.cpu,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Root,
    /// All processes with this lowercase name.
    Name(String),
    /// A process together with its descendants.
    Family(ProcessId),
    Process(ProcessId),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub key: Key,
    pub label: String,
    pub value: u64,
    /// Change since the baseline, over the processes still running.
    pub delta: i64,
    pub count: usize,
    /// Set for a single process.
    pub process: Option<Process>,
    pub children: Vec<Node>,
}

impl Node {
    fn group(key: Key, label: String, mut children: Vec<Node>) -> Self {
        // Coarse size steps, then a fixed order, so that small changes between
        // refreshes don't make tiles swap places.
        children.sort_by_cached_key(|n| {
            let step = (n.value.max(1) as f64).log2() * 2.;
            let id = match &n.key {
                Key::Family(id) | Key::Process(id) => Some(*id),
                _ => None,
            };
            (Reverse(step as u32), n.label.to_lowercase(), id)
        });
        Node {
            key,
            label,
            value: children.iter().map(|c| c.value).sum(),
            delta: children.iter().map(|c| c.delta).sum(),
            count: children.iter().map(|c| c.count).sum(),
            process: None,
            children,
        }
    }

    pub fn child(&self, key: &Key) -> Option<&Node> {
        self.children.iter().find(|c| c.key == *key)
    }
}

/// Each process at an earlier moment.
pub type Baseline = HashMap<ProcessId, Process>;

pub fn build(
    processes: &[Process],
    grouping: Grouping,
    metric: Metric,
    baseline: &Baseline,
    filter: &str,
) -> Node {
    let filter = filter.trim().to_lowercase();
    let shown: Vec<&Process> = processes
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&filter) || p.id.pid.to_string() == filter)
        .collect();
    let leaf = |p: &Process, label: String| {
        let value = metric.of(p);
        Node {
            key: Key::Process(p.id),
            label,
            value,
            // A process missing from the baseline has grown from nothing.
            delta: value as i64 - baseline.get(&p.id).map_or(0, |b| metric.of(b)) as i64,
            count: 1,
            process: Some(p.clone()),
            children: Vec::new(),
        }
    };
    let children = match grouping {
        Grouping::Flat => shown.iter().map(|p| leaf(p, p.name.clone())).collect(),
        Grouping::Name => {
            let mut names: BTreeMap<String, Vec<&Process>> = BTreeMap::new();
            for p in &shown {
                names.entry(p.name.to_lowercase()).or_default().push(p);
            }
            names
                .into_iter()
                .map(|(name, members)| match members[..] {
                    [only] => leaf(only, only.name.clone()),
                    _ => Node::group(
                        Key::Name(name),
                        members[0].name.clone(),
                        members
                            .iter()
                            .map(|p| leaf(p, format!("PID {}", p.id.pid)))
                            .collect(),
                    ),
                })
                .collect()
        }
        Grouping::Parent => {
            let by_pid: HashMap<u32, ProcessId> = shown.iter().map(|p| (p.id.pid, p.id)).collect();
            let mut roots = Vec::new();
            let mut children: HashMap<ProcessId, Vec<&Process>> = HashMap::new();
            for p in &shown {
                match by_pid.get(&p.parent_pid) {
                    // A "parent" newer than its child is an unrelated process that
                    // reused the PID. Requiring strict order also rules out cycles.
                    Some(parent) if *parent < p.id => children.entry(*parent).or_default().push(p),
                    _ => roots.push(*p),
                }
            }
            fn family(
                p: &Process,
                children: &HashMap<ProcessId, Vec<&Process>>,
                leaf: &impl Fn(&Process, String) -> Node,
            ) -> Node {
                let own = leaf(p, p.name.clone());
                let Some(kids) = children.get(&p.id) else {
                    return own;
                };
                let mut nodes: Vec<Node> = kids.iter().map(|k| family(k, children, leaf)).collect();
                nodes.push(own);
                Node::group(Key::Family(p.id), p.name.clone(), nodes)
            }
            roots
                .into_iter()
                .map(|p| family(p, &children, &leaf))
                .collect()
        }
    };
    Node::group(Key::Root, "All processes".into(), children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, created: i64, parent_pid: u32, name: &str, mb: u64) -> Process {
        Process {
            id: ProcessId { created, pid },
            parent_pid,
            name: name.into(),
            private_working_set: mb,
            commit: mb * 2,
            cpu_time: 0,
            cpu: mb * 3,
            threads: 1,
            handles: 1,
        }
    }

    fn sample() -> Vec<Process> {
        vec![
            process(10, 1, 0, "shell.exe", 5),
            process(20, 2, 10, "Web.exe", 100),
            process(21, 3, 20, "web.exe", 50),
            // Its parent has exited and PID 30 now belongs to a newer process.
            process(22, 4, 30, "orphan.exe", 7),
            process(30, 5, 10, "late.exe", 1),
        ]
    }

    fn build_sample(grouping: Grouping, filter: &str) -> Node {
        build(
            &sample(),
            grouping,
            Metric::WorkingSet,
            &Baseline::new(),
            filter,
        )
    }

    #[test]
    fn every_grouping_keeps_the_total() {
        for grouping in [Grouping::Name, Grouping::Parent, Grouping::Flat] {
            let root = build_sample(grouping, "");
            assert_eq!((root.value, root.count), (163, 5), "{grouping:?}");
        }
    }

    #[test]
    fn names_group_without_regard_to_case() {
        let root = build_sample(Grouping::Name, "");
        let web = root.child(&Key::Name("web.exe".into())).unwrap();
        assert_eq!((web.value, web.count), (150, 2));
        assert_eq!(root.children.len(), 4);
    }

    #[test]
    fn families_ignore_reused_parent_pids() {
        let root = build_sample(Grouping::Parent, "");
        assert_eq!(root.children.len(), 2);
        let shell = &root.children[0];
        assert_eq!((shell.label.as_str(), shell.value), ("shell.exe", 156));
        // The parent's own memory sits beside its children.
        let own = shell.child(&Key::Process(ProcessId {
            created: 1,
            pid: 10,
        }));
        assert_eq!(own.unwrap().value, 5);
        assert_eq!(root.children[1].label, "orphan.exe");
    }

    #[test]
    fn filters_by_name_or_pid() {
        assert_eq!(build_sample(Grouping::Flat, "WEB").count, 2);
        assert_eq!(
            build_sample(Grouping::Flat, "22").children[0].label,
            "orphan.exe"
        );
        assert_eq!(build_sample(Grouping::Flat, "nothing").count, 0);
    }

    #[test]
    fn delta_is_relative_to_the_baseline() {
        let old = process(20, 2, 10, "Web.exe", 130);
        let baseline = Baseline::from([(old.id, old)]);
        let root = build(&sample(), Grouping::Flat, Metric::Commit, &baseline, "web");
        let deltas: Vec<i64> = root.children.iter().map(|c| c.delta).collect();
        assert_eq!(deltas, [-60, 100]);
        let root = build(&sample(), Grouping::Flat, Metric::Cpu, &baseline, "web");
        assert_eq!((root.value, root.delta), (450, 60));
    }
}
