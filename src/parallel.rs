//! Dispatch disjoint, bounded ranges. Only the coordinator mutates the lineage.
//! Returning results in input order preserves tie breaking and floating point sums.
use anyhow::{Result, anyhow};
use std::thread;

pub(crate) fn ordered<W: Send, T: Sync, R: Send>(
    workers: &mut [W],
    tasks: &[T],
    query: impl Fn(&mut W, &T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    if tasks.is_empty() {
        return Ok(vec![]);
    }
    let batch = |worker: &mut W, part: &[T]| {
        part.iter()
            .map(|task| query(worker, task))
            .collect::<Result<Vec<R>>>()
    };
    if workers.len() == 1 || tasks.len() == 1 {
        return batch(&mut workers[0], tasks);
    }
    let size = tasks.len().div_ceil(workers.len());
    thread::scope(|scope| {
        let mut jobs = Vec::new();
        for (worker, part) in workers.iter_mut().zip(tasks.chunks(size)) {
            jobs.push(thread::Builder::new().spawn_scoped(scope, move || batch(worker, part))?);
        }
        let mut output = Vec::with_capacity(tasks.len());
        for job in jobs {
            output.extend(job.join().map_err(|_| anyhow!("Tarama işçisi durdu"))??);
        }
        Ok(output)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_by_input_order_and_propagate_failures() {
        let mut ids = [0, 1, 2];
        let items = [0, 1, 2, 3, 4, 5, 6, 7];
        let values = ordered(&mut ids, &items, |w, n| Ok((*w, *n))).unwrap();
        assert_eq!(
            values,
            [
                (0, 0),
                (0, 1),
                (0, 2),
                (1, 3),
                (1, 4),
                (1, 5),
                (2, 6),
                (2, 7)
            ]
        );
        assert!(
            ordered(&mut ids, &items, |_, n| {
                anyhow::ensure!(*n != 5, "stop");
                Ok(())
            })
            .is_err()
        );
    }
}
