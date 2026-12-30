use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cpu {
    pub pos: Pos,
    pub bytes: i64,
    pub coprocessors: usize,
    pub busy: bool,
}
#[derive(Clone, Debug)]
pub struct CraftPlan {
    pub bytes: i64,
    pub ready: bool,
    pub used: Vec<(AeKey, i64)>,
    pub missing: Vec<(AeKey, i64)>,
    pub emitted: Vec<(AeKey, i64)>,
    pub steps: Vec<(AeKey, i64)>,
    pub cpus: Vec<Cpu>,
}
/// Scoped to a level. The sequence is persisted alongside the CPU's job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobId {
    pub dimension: String,
    pub cpu: Pos,
    pub sequence: i64,
}
#[derive(Clone, Debug)]
pub struct JobStatus {
    pub id: JobId,
    pub output: AeKey,
    pub remaining: i64,
    pub paused: bool,
    pub waiting: bool,
    pub requester: Option<Pos>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobAction {
    Pause,
    Resume,
    Cancel,
}
impl MeNetwork {
    pub fn cpus(&self, h: &dyn Host) -> Vec<Cpu> {
        autocrafting::cpu_list(h, self.level, &self.network)
    }
    pub fn jobs(&self, h: &dyn Host) -> Vec<JobStatus> {
        autocrafting::job_list(h, self.level, &self.network)
    }
    pub fn control_job(&self, h: &mut dyn ServerHost, id: &JobId, action: JobAction) -> bool {
        // The caller may have retained its snapshot across a cable split.
        let Some(live)=network_at(h,self.level,self.pos) else{return false;};
        autocrafting::control_job(h, self.level, &live.network, id, action)
    }
    pub fn plan(
        &self,
        h: &mut dyn ServerHost,
        key: &AeKey,
        count: i64,
    ) -> Result<CraftPlan, CraftingError> {
        let count = checked_count(count)?;
        if !self.is_craftable(h, key) {
            return Err(CraftingError::NotCraftable);
        }
        autocrafting::addon_plan(h, self.level, &self.network, key, count)
            .ok_or(CraftingError::Rejected)
    }
    pub fn submit(
        &self,
        h: &mut dyn ServerHost,
        key: &AeKey,
        count: i64,
        cpu: Option<Pos>,
    ) -> Result<JobId, CraftingError> {
        let count = checked_count(count)?;
        if self.network.cpus.is_empty() {
            return Err(CraftingError::NoCpu);
        }
        if !self.is_craftable(h, key) {
            return Err(CraftingError::NotCraftable);
        }
        let owner = Requester {
            pos: self.pos,
            face: Direction::Down,
            mounted: false,
        };
        if autocrafting::requested_by(h, self.level, &self.network, owner) {
            return Err(CraftingError::AlreadyRequested);
        }
        autocrafting::submit_tracked(h, self.level, &self.network, key, count, owner, cpu)
            .ok_or(CraftingError::Rejected)
    }
}
fn checked_count(count: i64) -> Result<u32, CraftingError> {
    u32::try_from(count)
        .ok()
        .filter(|n| (1..=autocrafting::MAX_REQUEST).contains(n))
        .ok_or(CraftingError::InvalidAmount)
}
#[test]
fn rejects_overflow() {
    for n in [-1, 0, 65_536, i64::MAX] {
        assert_eq!(checked_count(n), Err(CraftingError::InvalidAmount));
    }
    assert_eq!(checked_count(4095),Ok(4095));
    assert_eq!(checked_count(4096), Ok(4096));
    assert_eq!(checked_count(65_535), Ok(65_535));
}
