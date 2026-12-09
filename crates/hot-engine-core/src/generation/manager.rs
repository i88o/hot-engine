
use tokio::sync::{Mutex, RwLock};

use super::{GenerationState, SharedGeneration};

pub struct GenerationManager {
    current: RwLock<Option<SharedGeneration>>,
    update_lock: Mutex<()>,
}

impl GenerationManager {
    pub fn new() -> Self {
        Self {
            current: RwLock::new(None),
            update_lock: Mutex::new(()),
        }
    }

    /// 获取当前 Active Generation。
    pub async fn current(&self) -> Option<SharedGeneration> {
        let current = self.current.read().await;

        current.as_ref().and_then(|generation| {
            if generation.state() == GenerationState::Active {
                Some(generation.clone())
            } else {
                None
            }
        })
    }

    /// 激活新 Generation，并退役旧 Generation。
    ///
    /// 同一个 Generation 不应同时交给多个 Manager 管理。
    pub async fn activate(
        &self,
        generation: SharedGeneration,
    ) -> Result<Option<SharedGeneration>, GenerationState> {
        // 串行化所有更新。
        let _update_guard = self.update_lock.lock().await;

        // 锁定当前版本，避免读取者看到中间状态。
        let mut current = self.current.write().await;

        // 候选版本必须是 Created。
        let candidate_state = generation.state();

        if candidate_state != GenerationState::Created {
            return Err(candidate_state);
        }

        // 当前版本如果存在，必须是 Active。
        if let Some(old_generation) = current.as_ref() {
            let old_state = old_generation.state();

            if old_state != GenerationState::Active {
                return Err(old_state);
            }
        }

        // 先激活候选版本。
        generation.activate()?;

        // 再退役旧版本。
        if let Some(old_generation) = current.as_ref() {
            if let Err(error_state) = old_generation.retire() {
                // 旧版本退役失败，回滚候选版本。
                //
                // 在单 Manager 管理约束下，
                // 此回滚应当能够成功。
                if let Err(rollback_state) =
                    generation.rollback_activation()
                {
                    return Err(rollback_state);
                }

                return Err(error_state);
            }
        }

        // 所有状态转换成功后，才替换当前版本。
        let previous = current.replace(generation);

        Ok(previous)
    }

    /// 移除当前 Generation，并将其标记为 Retired。
    pub async fn clear(
        &self,
    ) -> Option<SharedGeneration> {
        let _update_guard = self.update_lock.lock().await;

        let mut current = self.current.write().await;

        if let Some(generation) = current.as_ref() {
            if generation.state() == GenerationState::Active {
                if generation.retire().is_err() {
                    return None;
                }
            } else {
                return None;
            }
        }

        current.take()
    }
}

impl Default for GenerationManager {
    fn default() -> Self {
        Self::new()
    }
}
