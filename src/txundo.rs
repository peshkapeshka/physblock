//! Откат хранилищ машин при отмене транзакции Horizon.
//!
//! Чаша, жернова, пила, активатор, метатель, слив и дробилка держат предметы в статических
//! картах мода (так они переносились из Create, где это поля блок-сущности). Horizon при
//! отмене транзакции (`host.transaction` с ошибкой, симуляция вставки) возвращает только своё:
//! слоты блок-сущностей и вложения (attachments). Статическая карта осталась бы изменённой —
//! отсюда потеря или лишняя копия предмета.
//!
//! Журнал: обработчик перед изменением своей карты зовёт [`record`] со снимком прежнего
//! содержимого. Внутри открытой транзакции `record` пишет новую метку во вложение чанка
//! машины — запись вложения игра журналирует, и отмена возвращает прежнюю метку. При следующем
//! обращении к машине ([`settle`]) метки сверяются с записями журнала от новой к старой: запись,
//! чья метка жива, осталась; запись, чью метку игра откатила, — отменена, и её снимок
//! возвращается в карту. Вне транзакции записи не нужны.

use mod_api::{AttachmentType, Holder, ServerHost, TransactionLifecycle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static MARK: AttachmentType<u64> = AttachmentType {
    namespace: "physblock",
    name: "tx_mark",
    default: || 0,
    codec: None,
    copy_on_death: false,
    sync: false,
};

static EPOCH: AtomicU64 = AtomicU64::new(1);

struct Entry {
    dim: String,
    chunk: [i32; 2],
    epoch: u64,
    prev: u64,
    undo: Box<dyn FnOnce() + Send>,
}

static PENDING: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn chunk_of(pos: [i32; 3]) -> [i32; 2] {
    [pos[0] >> 4, pos[2] >> 4]
}

fn mark(host: &mut dyn ServerHost, chunk: [i32; 2]) -> Option<u64> {
    MARK.get_existing(host, Holder::Chunk(chunk)).ok().map(|v| v.unwrap_or(0))
}

fn open(host: &dyn ServerHost) -> bool {
    !matches!(host.transaction_lifecycle(), TransactionLifecycle::None)
}

/// Сверить журнал машины в чанке `pos` (измерение `dim`) с метками игры: отменённые
/// транзакцией изменения вернуть, окончательно принятые забыть. Зови до чтения и изменения
/// хранилища машины (в обработчике и в тике).
pub(crate) fn settle(host: &mut dyn ServerHost, dim: &str, pos: [i32; 3]) {
    let chunk = chunk_of(pos);
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if !pending.iter().any(|e| e.chunk == chunk && e.dim == dim) {
        return;
    }
    let Some(mut current) = mark(host, chunk) else { return };
    let finished = !open(host);
    let mut undo = Vec::new();
    let mut i = pending.len();
    while i > 0 {
        i -= 1;
        if pending[i].chunk != chunk || pending[i].dim != dim {
            continue;
        }
        if pending[i].epoch == current {
            current = pending[i].prev;
            if finished {
                pending.remove(i);
            }
        } else {
            undo.push(pending.remove(i));
        }
    }
    drop(pending);
    // От новой записи к старой: снимок старшей записи ложится последним.
    for e in undo {
        (e.undo)();
    }
}

/// Запомнить изменение хранилища машины в `pos`: `snapshot` снимает содержимое до изменения и
/// даёт то, что вернёт его при отмене (None — машины нет). Вне транзакции снимок не делается.
pub(crate) fn record<U: FnOnce() + Send + 'static>(
    host: &mut dyn ServerHost,
    dim: &str,
    pos: [i32; 3],
    snapshot: impl FnOnce() -> Option<U>,
) {
    if !open(host) {
        return;
    }
    let chunk = chunk_of(pos);
    let Some(prev) = mark(host, chunk) else { return };
    let Some(undo) = snapshot() else { return };
    let epoch = EPOCH.fetch_add(1, Ordering::Relaxed);
    if MARK.set(host, Holder::Chunk(chunk), epoch).is_err() {
        return;
    }
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(Entry {
        dim: dim.to_owned(),
        chunk,
        epoch,
        prev,
        undo: Box::new(undo),
    });
}

/// Мир закрывается: журнал больше не нужен.
pub(crate) fn clear() {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
