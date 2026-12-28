//! Create 6.0.10 (MIT): SignalBoundary, SignalEdgeGroup, SignalPropagator,
//! Train.frontSignalListener/backSignalListener. Groups are split at edge-point
//! coordinates, not at whole graph edges (a straight edge can host several signals).
use super::*;

pub(super) type Nodes = [[i32; 3]; 2];
pub(super) type Point = [i32; 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Aspect { Invalid, Red, Yellow, Green }
#[derive(Clone, Copy, Debug)]
pub(super) struct Edge { pub nodes: Nodes, pub len: f64 }
#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub nodes: Nodes, pub at: f64, pub cell: IVec3, pub cross: bool, pub power: bool,
}
#[derive(Default)]
struct Set(Vec<usize>);
impl Set {
    fn add(&mut self) -> usize { let i = self.0.len(); self.0.push(i); i }
    fn root(&mut self, mut a: usize) -> usize {
        while self.0[a] != a {
            self.0[a] = self.0[self.0[a]];
            a = self.0[a];
        }
        a
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a,b) = (self.root(a), self.root(b));
        self.0[b] = a;
    }
}
type Sections = Vec<(f64, usize)>;
#[derive(Clone, Copy)]
struct Gate { positive: bool, from: usize, to: usize, cut: Cut }
#[derive(Default)]
pub(super) struct Graph {
    reservations: HashMap<usize, Claim>,
    overlap: HashMap<usize, HashSet<u128>>,
    segments: HashMap<Nodes, (f64, Sections)>,
    adjacent: HashMap<Point, Vec<(Point, f64)>>,
    gates: Vec<Gate>,
    by_edge: HashMap<Nodes,Vec<usize>>,
    from: HashMap<usize, Vec<usize>>,
    occupied: HashMap<usize, HashSet<u128>>,
    observed: HashMap<IVec3, HashSet<u128>>,
    uncertain: HashSet<u128>,
}

// Runtime-only: the persistent source of truth is the travelling axles and
// route. A claim is reconstructed on a checked graph rebuild and expires if the
// owner cancels/reverses, unloads, or is no longer scouting its route.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Claim {
    train: u128,
    gate: IVec3,
    nodes: Nodes,
    at: f64,
    cross: bool,
    until: i64,
}
#[derive(Clone, Copy)]
struct Checkpoint {
    distance: f64,
    gate: Option<usize>, // no signal for this direction
    boundary: usize,     // physical edge point even from its unsigned side
}

fn sorted([a,b]: Nodes) -> Nodes { [a.min(b), a.max(b)] }
const EPS: f64 = 1.0e-6;
fn crossed(a: f64, b: f64, p: f64) -> bool {
    b > a && a <= p && p < b || a > b && b < p && p <= a
}

impl Graph {
    pub(super) fn build(edges: &[Edge], cuts: &[Cut]) -> Self {
        let mut set = Set::default();
        let mut nodes = HashMap::new();
        let mut g = Self::default();
        let mut cuts_at = HashMap::<Nodes, Vec<Cut>>::new();
        for &c in cuts { cuts_at.entry(sorted(c.nodes)).or_default().push(c); }
        for &Edge { nodes: nd, len } in edges {
            let n = sorted(nd);
            if g.segments.contains_key(&n) || len <= EPS && len != 0. || !len.is_finite() { continue; }
            let a = *nodes.entry(n[0]).or_insert_with(|| set.add());
            let b = *nodes.entry(n[1]).or_insert_with(|| set.add());
            g.adjacent.entry(n[0]).or_default().push((n[1], len));
            g.adjacent.entry(n[1]).or_default().push((n[0], len));
            let list = cuts_at.remove(&n).unwrap_or_default();
            let mut cut: Vec<_> = list.into_iter().map(|c| {
                let pos = if c.nodes == n { c.at } else { len - c.at };
                (pos.clamp(0., len), c)
            }).collect();
            cut.sort_by(|a,b| a.0.total_cmp(&b.0).then_with(|| a.1.cell.to_array().cmp(&b.1.cell.to_array())));
            let mut prev = a;
            let mut subs = vec![(0., a)];
            let mut at = 0;
            while at < cut.len() {
                let d = cut[at].0;
                let next = set.add();
                subs.push((d, next));
                while at < cut.len() && (cut[at].0-d).abs() <= EPS {
                    let c = cut[at].1;
                    let positive = c.nodes == n;
                    let (from,to) = if positive { (prev,next) } else { (next,prev) };
                    g.by_edge.entry(n).or_default().push(g.gates.len());
                    g.gates.push(Gate { positive, from, to, cut: c });
                    at += 1;
                }
                prev = next;
            }
            set.join(prev,b);
            g.segments.insert(n,(len,subs));
        }
        for (_, parts) in g.segments.values_mut() {
            for (_, id) in parts { *id = set.root(*id); }
        }
        for (i, gate) in g.gates.iter_mut().enumerate() {
            gate.from = set.root(gate.from);
            gate.to = set.root(gate.to);
            g.from.entry(gate.from).or_default().push(i);
        }
        g
    }
    /// Signals on this network and the groups they split it into.
    pub(super) fn counts(&self) -> (usize, usize) {
        let mut cuts: Vec<_> = self.gates.iter().map(|g| (sorted(g.cut.nodes), g.from.min(g.to), g.from.max(g.to))).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let groups: HashSet<usize> = self.gates.iter().flat_map(|g| [g.from, g.to]).collect();
        (cuts.len(), groups.len())
    }
    pub(super) fn direct_span(&self, nodes: Nodes, a: f64, b: f64) -> bool {
        self.length(nodes).is_some_and(|len|
            a.is_finite() && b.is_finite() && a.min(b) >= -EPS && a.max(b) <= len + EPS)
    }
    /// A lever can force the displayed red aspect without proving occupation.
    /// Likewise our conservative unknown-trail guard is not proof of another
    /// train. Match SignalEdgeGroup::isThisOccupiedUnless using actual owners.
    pub(super) fn confirmed_occupied(&self, group: usize, train: u128) -> bool {
        self.reservations.contains_key(&group)
            || self.occupied.get(&group).is_some_and(|ids| ids.iter().any(|id| *id != train))
    }
    pub(super) fn entering(&self, nodes: Nodes, a: f64, b: f64) -> impl Iterator<Item = usize> + '_ {
        self.checkpoints(nodes, a, b).into_iter().map(|check| {
            let gate = self.gates[check.boundary];
            if check.gate.is_some() { gate.to } else { gate.from }
        })
    }
    pub(super) fn length(&self,nodes:Nodes)->Option<f64>{Some(self.segments.get(&sorted(nodes))?.0)}
    fn normalize(&self, nodes: Nodes, distance: f64) -> Option<(Nodes,f64,f64)> {
        let key = sorted(nodes);
        let len = self.segments.get(&key)?.0;
        let d = if key == nodes { distance } else { len-distance };
        Some((key,d.clamp(0.,len),len))
    }
    fn occupy_span(&mut self, train: u128, nodes: Nodes, a: f64,b: f64, observers: &[(IVec3,Nodes,f64)]) {
        let (lo,hi) = (a.min(b),a.max(b));
        let Some((len,v)) = self.segments.get(&nodes) else { return };
        for (i,&(start,group)) in v.iter().enumerate() {
            let end = v.get(i+1).map_or(*len,|q|q.0);
            if start <= hi && end >= lo {
                self.occupied.entry(group).or_default().insert(train);
            }
        }
        for &(cell,node,at) in observers {
            if let Some((key, d, _)) = self.normalize(node,at)
                && key == nodes && (lo..=hi).contains(&d)
            {
                self.observed.entry(cell).or_default().insert(train);
            }
        }
    }

    /// For a multi-carriage train mark all edges between successive wheel sets,
    /// including intervals containing no axle. Distances, not entity boxes, govern
    /// occupied groups and observer lifetime; unloaded trains can still occupy.
    pub(super) fn occupy(&mut self, train: u128, wheels: &[(Nodes, f64)], trail:&[Nodes], gaps:&[f64], obs: &[(IVec3,Nodes,f64)]) {
        let wheels: Vec<_> = wheels.iter().rev().map(|&(n,d)| self.normalize(n,d)).collect();
        for &(n,d,_) in wheels.iter().flatten() { self.occupy_span(train,n,d,d,obs); }
        // The saved trail can retain older laps behind the train. Anchor at
        // the actual leading axle and walk towards the tail, never at history
        // index zero. A removed/recompressed edge invalidates that span rather
        // than inventing vacancy at a junction.
        let mut front_cursor=wheels.last().and_then(|w|w.as_ref()).and_then(|(n,_,_)|
            trail.iter().rposition(|&edge|sorted(edge)==*n));
        if !gaps.is_empty() && wheels.len()>0 && gaps.len()+1!=wheels.len() {
            self.uncertain.insert(train);
        }
        for (k,pair) in wheels.windows(2).enumerate().rev() {
            let [Some((n,a,len_a)),Some((m,b,len_b))]=pair else {
                self.uncertain.insert(train);
                front_cursor=None;
                continue;
            };
            let gap=gaps.get(wheels.len()-2-k).copied();
            let matches_gap=|len:f64|len>=-EPS && gap.is_none_or(|known|(len-known).abs()<1e-5);
            let cursor=front_cursor.filter(|&i|sorted(trail[i])==*m);
            let forwards=|edge:Nodes,n:Nodes,d:f64,len:f64|if edge==n{d}else{len-d};
            let path=cursor.and_then(|j|{
                let end=forwards(trail[j],*m,*b,*len_b);
                let mut full=0.;
                for i in (0..=j).rev(){
                    let e=trail[i];
                    if i<j && e[1]!=trail[i+1][0]{break;}
                    let Some(len)=self.length(e)else{break;};
                    if sorted(e)==*n {
                        let start=forwards(e,*n,*a,*len_a);
                        if matches_gap(if i==j {end-start}else{len-start+full+end}){
                            return Some((i,&trail[i..=j]));
                        }
                        // With no known gap, don't guess an older lap after
                        // reverse wheel order on the same edge.
                        if gap.is_none(){break;}
                    }
                    if i<j{full+=len;}
                    if gap.is_some_and(|known|full+end>known+1e-5){break;}
                }
                None
            });
            if let Some((i,walk))=path {
                front_cursor=Some(i);
                if walk.len()==1 {
                    self.occupy_span(train,*n,*a,*b,obs);
                    continue;
                }
                self.occupy_span(train,*n,*a,if walk[0][1]==n[0]{0.}else{*len_a},obs);
                for &edge in &walk[1..walk.len()-1]{
                    let key=sorted(edge);
                    let len=self.segments[&key].0;
                    self.occupy_span(train,key,0.,len,obs);
                }
                self.occupy_span(train,*m,if walk[walk.len()-1][0]==m[0]{0.}else{*len_b},*b,obs);
            } else if n==m && matches_gap((a-b).abs()) {
                if let Some(j)=cursor && gap.is_none() && trail[..j].iter().any(|&e|sorted(e)==*n) {
                    self.uncertain.insert(train);
                    front_cursor=None;
                } else {
                    self.occupy_span(train,*n,*a,*b,obs);
                }
            } else if let Some(&shared)=n.iter().find(|p|m.contains(p))
                && n.iter().filter(|p|m.contains(p)).count()==1
                && self.adjacent.get(&shared).is_some_and(|a|a.len()==2)
            {
                let a_end=if shared==n[0]{0.}else{*len_a};
                let b_start=if shared==m[0]{0.}else{*len_b};
                if matches_gap((a_end-a).abs()+(b-b_start).abs()){
                    self.occupy_span(train,*n,*a,a_end,obs);
                    self.occupy_span(train,*m,b_start,*b,obs);
                    front_cursor=cursor.and_then(|j|j.checked_sub(1)).filter(|&i|sorted(trail[i])==*n);
                    continue;
                }
                self.uncertain.insert(train);
                front_cursor=None;
            } else {
                self.uncertain.insert(train);
                front_cursor=None;
            }
        }
    }
    pub(super) fn group_at(&self,nodes:Nodes,distance:f64)->impl Iterator<Item=usize>+'_ {
        self.normalize(nodes,distance).into_iter().flat_map(move |(n,d,len)|{
            let parts=&self.segments[&n].1;
            parts.iter().enumerate().filter_map(move |(i,&(start,g))|{
                (d+EPS>=start && d<=parts.get(i+1).map_or(len,|p|p.0)+EPS).then_some(g)
            })
        })
    }
    pub(super) fn local_busy(&self,group:usize)->HashSet<u128>{
        let mut ids=self.uncertain.clone();
        ids.extend(self.occupied.get(&group).into_iter().flatten());
        ids.extend(self.reservations.get(&group).map(|c|c.train));
        ids
    }
    pub(super) fn set_overlap(&mut self,group:usize,owners:HashSet<u128>){self.overlap.insert(group,owners);}
    fn group_busy(&self, group: usize, except: Option<u128>, lamp: Option<Gate>) -> bool {
        self.uncertain.iter().any(|t|Some(*t)!=except)
            || self.overlap.get(&group).is_some_and(|ts|ts.iter().any(|t|Some(*t)!=except))
            || self.occupied.get(&group).is_some_and(|ts| ts.iter().any(|t|Some(*t)!=except))
            || self.reservations.get(&group).is_some_and(|c| {
                Some(c.train)!=except && lamp.is_none_or(|g| {
                    g.cut.nodes!=c.nodes || (g.cut.at-c.at).abs()>EPS || g.to!=group
                })
            })
    }
    fn forced(&self, gate: Gate) -> bool {
        gate.cut.power || self.from.get(&gate.from).into_iter().flatten().any(|&j| {
            let g = self.gates[j];
            g.to==gate.to && g.positive==gate.positive && g.cut.nodes==gate.cut.nodes
                && (g.cut.at-gate.cut.at).abs()<=EPS && g.cut.power
        })
    }
    fn aspect(&self, i: usize, visiting: &mut HashSet<usize>) -> Aspect {
        let gate = self.gates[i];
        if gate.from==gate.to || !visiting.insert(i) {return Aspect::Invalid;}
        let state=if self.forced(gate) || self.group_busy(gate.to,None,Some(gate)) {
            Aspect::Red
        } else if !gate.cut.cross || visiting.len()>=64 {
            Aspect::Green
        } else {
            let mut all_free=true;
            let mut none_free=true;
            for &j in self.from.get(&gate.to).into_iter().flatten() {
                let next=self.gates[j];
                if next.to==gate.from && sorted(next.cut.nodes)==sorted(gate.cut.nodes)
                    && self.normalize(next.cut.nodes,next.cut.at).zip(self.normalize(gate.cut.nodes,gate.cut.at))
                        .is_some_and(|(a,b)|(a.1-b.1).abs()<=EPS)
                {continue;}
                let state=self.aspect(j,visiting);
                all_free&=matches!(state,Aspect::Green|Aspect::Invalid);
                none_free&=state==Aspect::Red;
            }
            if all_free {Aspect::Green} else if none_free {Aspect::Red} else {Aspect::Yellow}
        };
        visiting.remove(&i);
        state
    }
    pub(super) fn aspects(&self) -> impl Iterator<Item=(IVec3,Aspect,bool)> + '_ {
        self.gates.iter().enumerate().map(|(i,g)| {
            let dual = self.gates.iter().any(|x| x.from == g.to && x.to == g.from && x.positive != g.positive
                && sorted(x.cut.nodes) == sorted(g.cut.nodes)
                && self.normalize(x.cut.nodes,x.cut.at).zip(self.normalize(g.cut.nodes,g.cut.at))
                    .is_some_and(|(a,b)| (a.1-b.1).abs() <= EPS));
            (g.cut.cell,self.aspect(i,&mut HashSet::new()),dual)
        })
    }
    /// Walk the precise directed route chosen by the train's branch/tangent
    /// planner. Opposite-only boundaries are represented as blocked, not omitted.
    fn checkpoints(&self, nodes: Nodes, a:f64, b:f64) -> Vec<Checkpoint> {
        let Some((key,a,_))=self.normalize(nodes,a) else {return vec![];};
        let Some((_,b,_))=self.normalize(nodes,b) else {return vec![];};
        let mut found:Vec<_>=self.by_edge.get(&key).into_iter().flatten().filter_map(|&i| {
            let g=self.gates[i];
            let (_,at,_)=self.normalize(g.cut.nodes,g.cut.at)?;
            crossed(a,b,at).then_some(((a-at).abs(), i, g.positive==(b>a)))
        }).collect();
        found.sort_by(|a,b|a.0.total_cmp(&b.0).then_with(||b.2.cmp(&a.2)).then_with(||a.1.cmp(&b.1)));
        let mut result:Vec<Checkpoint>=Vec::new();
        for (distance,g,forward) in found {
            // Physical devices on the same directed side share one boundary.
            if result.last().is_none_or(|last|(last.distance-distance).abs()>EPS) {
                result.push(Checkpoint{distance,gate:forward.then_some(g),boundary:g});
            }
        }
        result
    }
    /// Red/occupied groups are dynamic waits. Only the absence of a signal
    /// facing this train on a boundary makes the interval one-way.
    pub(super) fn permits_direction(&self,nodes:Nodes,a:f64,b:f64)->bool{
        self.checkpoints(nodes,a,b).iter().all(|c|c.gate.is_some())
    }
    fn forward_checks(&self, nodes:Nodes, distance:f64, route:&[Nodes], end:Option<(Nodes,f64)>)
        -> Option<Vec<Checkpoint>>
    {
        let mut from=distance;
        let mut offset=0.;
        let mut checks=vec![];
        let cursor=route.iter().position(|&edge|edge==nodes)?;
        let mut prev=nodes[0];
        for (i,&edge) in route[cursor..].iter().enumerate() {
            if edge[0]!=prev {return None;}
            let len=self.segments.get(&sorted(edge))?.0;
            let mut stop_here=false;
            let finish=if let Some((target,d))=end && sorted(target)==sorted(edge) && cursor+i==route.len()-1 {
                stop_here=true;
                if target==edge {d}else{len-d}
            }else{len};
            if finish+EPS<from {return None;}
            for mut c in self.checkpoints(edge,from,finish) {
                c.distance+=offset;
                checks.push(c);
            }
            if stop_here {break;}
            offset+=finish-from;
            from=0.;
            prev=edge[1];
        }
        Some(checks)
    }
    fn claim(&mut self, gates:&[usize], train:u128, now:i64)->bool {
        // Validate the whole chain before claiming any group. A lease through a
        // different boundary owned by this train cannot mask a conflicting train.
        if gates.iter().any(|&i| {
            let gate=self.gates[i];
            self.forced(gate) || self.group_busy(gate.to,Some(train),None)
        }) {return false;}
        for &i in gates {
            let g=self.gates[i];
            self.reservations.insert(g.to,Claim {
                train,gate:g.cut.cell,nodes:g.cut.nodes,at:g.cut.at,cross:g.cut.cross,until:now.saturating_add(1),
            });
        }
        true
    }
    fn chain_end(&self, checks:&[Checkpoint], i:usize)->usize {
        let mut j=i+1;
        if checks[i].gate.is_some_and(|gate|self.gates[gate].cut.cross) {
            while j<checks.len() {
                j+=1;
                if checks[j-1].gate.is_none_or(|gate|!self.gates[gate].cut.cross) {break;}
            }
        }
        j
    }
    fn claim_checks(&mut self, checks:&[Checkpoint], i:usize, j:usize, train:u128, now:i64)->bool {
        checks[i..j].iter().map(|c|c.gate).collect::<Option<Vec<_>>>()
            .is_some_and(|gates|self.claim(&gates,train,now))
    }

    pub(super) fn scout(&mut self,train:u128,nodes:Nodes,at:f64,route:&[Nodes],
                            range:f64,end:Option<(Nodes,f64)>,now:i64)->Option<f64> {
        let checks=self.forward_checks(nodes,at,route,end)?;
        // Cancel obsolete claims on this graph immediately after a route change.
        let future:HashSet<_>=checks.iter().filter_map(|c|c.gate).map(|i|self.gates[i].cut.cell).collect();
        self.reservations.retain(|_,c|c.train!=train || future.contains(&c.gate));
        let mut i=0;
        while i<checks.len() && checks[i].distance<=range {
            let j=self.chain_end(&checks,i);
            if !self.claim_checks(&checks,i,j,train,now) {return Some(checks[i].distance);}
            i=j;
        }
        None
    }
    pub(super) fn permit(&mut self,train:u128,nodes:Nodes,a:f64,b:f64,route:&[Nodes],
                         end:Option<(Nodes,f64)>,now:i64)->bool {
        let crossed=self.checkpoints(nodes,a,b);
        if crossed.is_empty(){return true;}
        let Some((_,_,len))=self.normalize(nodes,a) else{return false;};
        let (dir,start)=if b>a {(nodes,a)}else{([nodes[1],nodes[0]],len-a)};
        if let Some(checks)=self.forward_checks(dir,start,route,end) {
            // A large step can span several boundaries on the same edge. First
            // prove every relevant chain atomically, then the train advances.
            let mut i=0;
            let mut required=vec![];
            while i<checks.len() && checks[i].distance<(b-a).abs() {
                let j=self.chain_end(&checks,i);
                let Some(chain)=checks[i..j].iter().map(|c|c.gate).collect::<Option<Vec<_>>>() else{return false;};
                required.extend(chain);
                i=j;
            }
            if !required.is_empty(){return self.claim(&required,train,now);}
        }
        if !route.is_empty(){return false;}
        // A manual train has no destination route. Never authorize ambiguous
        // yellow (the blocked direction may be the one the driver chooses).
        let Some(gates)=crossed.iter().map(|c|c.gate).collect::<Option<Vec<_>>>() else{return false;};
        if gates.iter().any(|&i|self.gates[i].cut.cross && self.gates[i].from!=self.gates[i].to
            && self.aspect(i,&mut HashSet::new()) != Aspect::Green
            && self.reservations.get(&self.gates[i].to).is_none_or(|c|c.train!=train))
        {return false;}
        self.claim(&gates,train,now)
    }
    pub(super) fn inherit(&mut self, old:Graph, active:&HashSet<u128>, now:i64) {
        let mut claims:Vec<_>=old.reservations.into_values().collect();
        claims.sort_by_key(|c|(c.train,c.gate.to_array()));
        for c in claims {
            if c.until<now || !active.contains(&c.train) {continue;}
            if let Some((_,g))=self.gates.iter().enumerate().find(|(_,g)| {
                g.cut.cell==c.gate && g.cut.nodes==c.nodes && g.cut.cross==c.cross
                    && (g.cut.at-c.at).abs()<=EPS && g.from!=g.to
            }) && !self.forced(*g) && !self.group_busy(g.to,Some(c.train),None) {
                self.reservations.insert(g.to,c);
            }
        }
    }
    pub(super) fn pass(&mut self, train:u128, n:Nodes,a:f64,b:f64,obs:&[(IVec3,Nodes,f64)]) {
        // Occupy first, then turn the consumed lease into physical occupation
        // so another train can never enter between these two operations.
        for c in self.checkpoints(n,a,b) {
            if let Some(i)=c.gate {
                let group=self.gates[i].to;
                if self.reservations.get(&group).is_some_and(|c|c.train==train) {
                    self.reservations.remove(&group);
                }
            }
        }
        let Some((key,a,_))=self.normalize(n,a) else { return };
        let Some((_,b,_))=self.normalize(n,b) else { return };
        self.occupy_span(train,key,a,b,obs);
    }
    pub(super) fn observers(&self, cell:IVec3)->impl Iterator<Item=u128>+'_ {
        self.observed.get(&cell).into_iter().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Point=[0,0,0];
    const B: Point=[10,0,0];
    const C: Point=[20,0,0];
    const D: Point=[10,0,10];
    fn cut(n:Nodes,at:f64,x:i32,cross:bool,power:bool)->Cut { Cut{nodes:n,at,cell:IVec3::X*x,cross,power} }
    #[test]
    fn two_signals_on_same_edge_protect_only_their_sections() {
        let edge=Edge{nodes:[A,B],len:10.};
        let mut g=Graph::build(&[edge],&[cut([A,B],3.,1,false,false),cut([A,B],7.,2,false,false)]);
        g.occupy(42,&[([A,B],5.)],&[],&[],&[]);
        assert_eq!(g.aspects().map(|(_,a,_)|a).collect::<Vec<_>>(),[Aspect::Red,Aspect::Green]);
        assert!(!g.permit(43,[A,B],2.,5.,&[],None,0));
        assert!(g.permit(42,[A,B],2.,5.,&[],None,0));
        assert!(!g.permit(43,[A,B],4.,2.,&[],None,0));
    }
    #[test]
    fn an_unsectioned_loop_is_invalid_visually_but_keeps_its_direction_and_redstone_hold(){
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.},
            Edge{nodes:[C,D],len:10.},Edge{nodes:[D,A],len:10.}];
        let mut g=Graph::build(&edges,&[cut([A,B],5.,0,true,false)]);
        assert_eq!(g.aspects().next().unwrap().1,Aspect::Invalid);
        assert!(g.permits_direction([A,B],2.,6.));
        assert!(!g.permits_direction([A,B],6.,2.));
        assert!(g.permits_direction([A,B],4.,2.));
        assert!(g.permit(31,[A,B],2.,6.,&[[A,B],[B,C]],None,0));
        let mut powered=Graph::build(&edges,&[cut([A,B],5.,0,true,true)]);
        assert!(!powered.permit(31,[A,B],2.,6.,&[[A,B],[B,C]],None,0));
    }
    #[test]
    fn chain_yellow_when_one_exit_is_red() {
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.},Edge{nodes:[B,D],len:10.}];
        let mut g=Graph::build(&edges,&[cut([A,B],5.,0,true,false),cut([B,C],5.,1,false,false),cut([B,D],5.,2,false,false)]);
        g.occupy(42,&[([B,C],8.)],&[],&[],&[]);
        assert_eq!(g.aspects().find(|(p,_,_)|*p==IVec3::ZERO).unwrap().1,Aspect::Yellow);
        assert!(!g.permit(2,[A,B],4.,6.,&[[A,B],[B,C]],None,0));
        assert!(g.permit(2,[A,B],4.,6.,&[[A,B],[B,D]],None,0));
    }
    #[test]
    fn chain_reservation_is_atomic_and_keeps_competing_boundaries_red() {
        const E:Point=[10,0,-10];
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.},
            Edge{nodes:[B,D],len:10.},Edge{nodes:[E,B],len:10.}];
        let cuts=[cut([A,B],5.,0,true,false),cut([E,B],5.,1,false,false),
            cut([B,C],5.,2,false,false),cut([B,D],5.,3,false,false)];
        let route=[[A,B],[B,C]];
        let mut g=Graph::build(&edges,&cuts);
        g.occupy(7,&[([B,C],8.)],&[],&[],&[]);
        assert_eq!(g.scout(1,[A,B],2.,&route,5.,None,20),Some(3.));
        assert!(g.reservations.is_empty());
        g.occupied.clear();
        assert_eq!(g.scout(1,[A,B],2.,&route,5.,None,20),None);
        assert_eq!(g.reservations.len(),2);
        assert_eq!(g.scout(2,[E,B],4.,&[[E,B],[B,D]],4.,None,20),Some(1.));
        let states:HashMap<_,_>=g.aspects().map(|(p,a,_)|(p.x,a)).collect();
        assert_eq!(states[&0],Aspect::Green);
        assert_eq!(states[&1],Aspect::Red);
        g.pass(1,[A,B],4.,6.,&[]);
        assert_eq!(g.reservations.len(),1);
        assert!(!g.permit(2,[E,B],4.,6.,&[],None,20));
        // The approaching train's remaining claim is still exclusive after a
        // topology rebuild; its stopped/cancelled route cannot leave a ghost lock.
        let mut next=Graph::build(&edges,&cuts);
        next.inherit(g,&HashSet::from([1]),21);
        assert_eq!(next.reservations.len(),1);
        assert!(!next.permit(2,[B,C],4.,6.,&[],None,21));
        let mut last=Graph::build(&edges,&cuts);
        last.inherit(next,&HashSet::new(),22);
        assert!(last.permit(2,[B,C],4.,6.,&[],None,22));
    }
    #[test]
    fn destination_before_chain_exit_does_not_claim_beyond_the_station() {
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.}];
        let cuts=[cut([A,B],5.,0,true,false),cut([B,C],5.,1,false,true)];
        let mut g=Graph::build(&edges,&cuts);
        let route=[[A,B],[B,C]];
        assert_eq!(g.scout(1,[A,B],2.,&route,5.,Some(([C,B],8.)),0),None);
        assert_eq!(g.reservations.len(),1);
        assert!(g.permit(1,[A,B],3.,6.,&route,Some(([C,B],8.)),0));
        let mut second=Graph::build(&edges,&cuts);
        assert_eq!(second.scout(1,[A,B],2.,&route,5.,Some(([B,C],7.)),0),Some(3.));
        assert!(second.reservations.is_empty());
    }
    #[test]
    fn opposed_reservation_blocks_bidirectional_entry_until_cancelled() {
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.}];
        let cuts=[cut([A,B],5.,0,false,false),cut([B,A],5.,1,false,false),
            cut([C,B],5.,2,false,false),cut([B,C],5.,3,false,false)];
        let mut g=Graph::build(&edges,&cuts);
        assert_eq!(g.scout(1,[A,B],2.,&[[A,B],[B,C]],5.,None,10),None);
        assert_eq!(g.scout(2,[C,B],2.,&[[C,B],[B,A]],5.,None,10),Some(3.));
        assert!(!g.permit(2,[C,B],3.,6.,&[],None,10));
        let mut next=Graph::build(&edges,&cuts);
        next.inherit(g,&HashSet::from([1]),12);
        assert!(next.permit(2,[C,B],3.,6.,&[],None,12));
    }
    #[test]
    fn reverse_crossing_uses_both_transformed_distances() {
        let mut g=Graph::build(&[Edge{nodes:[A,B],len:10.}],&[]);
        let obs=[(IVec3::X,[A,B],1.),(IVec3::Y,[A,B],6.)];
        g.pass(7,[B,A],2.,6.,&obs);
        assert_eq!(g.observers(IVec3::Y).collect::<Vec<_>>(),[7]);
        assert_eq!(g.observers(IVec3::X).count(),0);
    }
    #[test]
    fn train_trail_chooses_real_branch_and_missing_trail_fails_closed() {
        const E: Point=[20,0,10];
        const F: Point=[30,0,10];
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.},Edge{nodes:[B,D],len:10.},
            Edge{nodes:[C,E],len:10.},Edge{nodes:[D,E],len:10.},Edge{nodes:[E,F],len:10.}];
        let cuts=[cut([A,B],2.,1,false,false),cut([B,C],3.,2,false,false),cut([B,D],3.,3,false,false)];
        let wheels=[([E,F],5.),([A,B],5.)];
        let obs=[(IVec3::Y,[B,D],2.),(IVec3::Z,[B,C],2.)];
        let mut g=Graph::build(&edges,&cuts);
        g.occupy(1,&wheels,&[[A,B],[B,D],[D,E],[E,F]],&[],&obs);
        assert_eq!(g.observers(IVec3::Y).collect::<Vec<_>>(),[1]);
        assert_eq!(g.observers(IVec3::Z).count(),0);
        let mut uncertain=Graph::build(&edges,&cuts);
        uncertain.occupy(1,&wheels,&[],&[],&obs);
        assert!(!uncertain.permit(2,[A,B],1.,4.,&[],None,0));
    }
    #[test]
    fn latest_traversed_branch_not_an_old_lap_and_removed_edge_fails_closed() {
        const E:Point=[20,0,10];
        const F:Point=[30,0,10];
        let path=[[A,B],[B,C],[C,E],[E,F],[F,A],[A,B],[B,D],[D,E],[E,F]];
        let edges:Vec<_>=path.iter().map(|&nodes|Edge{nodes,len:10.}).collect();
        let wheels=[([E,F],5.),([A,B],5.)];
        let obs=[(IVec3::Y,[B,D],2.),(IVec3::Z,[B,C],2.)];
        let cuts=[cut([A,B],2.,1,false,false),cut([B,C],3.,2,false,false),cut([B,D],3.,3,false,false)];
        let mut g=Graph::build(&edges,&cuts);
        g.occupy(1,&wheels,&path,&[],&obs);
        assert_eq!(g.observers(IVec3::Y).collect::<Vec<_>>(),[1]);
        assert_eq!(g.observers(IVec3::Z).count(),0);
        let newer:Vec<_>=edges.into_iter().filter(|e|e.nodes!=[D,E]).collect();
        let mut g=Graph::build(&newer,&cuts);
        g.occupy(1,&wheels,&path,&[],&obs);
        assert!(g.uncertain.contains(&1));
        assert!(!g.permit(2,[A,B],1.,4.,&[],None,0));
    }
    #[test]
    fn measured_gaps_distinguish_same_edge_from_a_real_turn_around_a_loop() {
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.},
            Edge{nodes:[C,D],len:10.},Edge{nodes:[D,A],len:10.}];
        let trail=[[A,B],[B,C],[C,D],[D,A],[A,B]];
        let obs=[(IVec3::Y,[B,C],4.)];
        let wheels=[([A,B],4.),([A,B],2.)];
        let mut direct=Graph::build(&edges,&[]);
        direct.occupy(1,&wheels,&trail,&[2.],&obs);
        assert_eq!(direct.observers(IVec3::Y).count(),0);
        assert!(direct.uncertain.is_empty());
        let mut wrapped=Graph::build(&edges,&[]);
        wrapped.occupy(1,&wheels,&trail,&[42.],&obs);
        assert_eq!(wrapped.observers(IVec3::Y).collect::<Vec<_>>(),[1]);
        assert!(wrapped.uncertain.is_empty());
        let mut broken=Graph::build(&edges,&[]);
        broken.occupy(1,&wheels,&trail,&[9.],&obs);
        assert!(broken.uncertain.contains(&1));
    }
    #[test]
    fn observer_under_long_train_not_only_axles() {
        let edges=[Edge{nodes:[A,B],len:10.},Edge{nodes:[B,C],len:10.}];
        let mut g=Graph::build(&edges,&[]);
        let obs=[(IVec3::Y,[B,C],2.)];
        g.occupy(19,&[([C,B],6.),([A,B],6.)],&[[A,B],[B,C]],&[],&obs);
        assert_eq!(g.observers(IVec3::Y).collect::<Vec<_>>(),[19]);
    }
}
