//! The generic conformance checks of a vector backend (task 3.4). Each
//! backend test calls [`run`] on a fresh store; a failed check panics.

use super::{EmbKey, Error, KEY_BATCH, VectorStore};

fn fp(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

fn key(i: u32) -> EmbKey {
    let mut k = [0u8; 16];
    k[..4].copy_from_slice(&i.to_be_bytes());
    k
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let n = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    1.0 - dot / (n(a) * n(b))
}

pub async fn run<S: VectorStore>(s: &S) {
    let (a, b) = (fp('a'), fp('b'));
    // The schema step twice is a no-op; two dimension counts, two tables.
    s.ensure_schema(3, &a).await.unwrap();
    s.ensure_schema(3, &a).await.unwrap();
    s.ensure_schema(4, &b).await.unwrap();
    assert!(matches!(s.ensure_schema(3, "x").await, Err(Error::Data(_))));
    assert!(matches!(s.absent_keys(&fp('c'), &[key(1)]).await, Err(Error::Data(_))));

    // Absent keys: input order, each once, across batches.
    let many: Vec<EmbKey> = (0..(KEY_BATCH as u32 + 5)).rev().map(key).collect();
    let mut with_dup = many.clone();
    with_dup.push(many[0]);
    assert_eq!(s.absent_keys(&a, &with_dup).await.unwrap(), many);

    // Two concurrent inserts of one key leave one row; the first wins.
    let (x, y) = ([(key(1), vec![1.0, 0.0, 0.0])], [(key(1), vec![0.0, 1.0, 0.0])]);
    let (r1, r2) = tokio::join!(s.insert(&a, &x), s.insert(&a, &y));
    r1.unwrap();
    r2.unwrap();
    assert!(s.absent_keys(&a, &[key(1)]).await.unwrap().is_empty());
    let hits = s.nearest(&a, &[1.0, 1.0, 0.0], 10).await.unwrap();
    assert_eq!(hits.len(), 1);

    // A wrong dimension count is a data error.
    assert!(matches!(
        s.insert(&a, &[(key(9), vec![1.0])]).await,
        Err(Error::Data(_))
    ));
    assert!(matches!(s.nearest(&a, &[1.0], 1).await, Err(Error::Data(_))));

    // `nearest` returns the exact top rows, by distance then key.
    let rows: Vec<(EmbKey, Vec<f32>)> = (2..40u32)
        .map(|i| (key(i), vec![i as f32, (40 - i) as f32, (i % 7) as f32]))
        .collect();
    s.insert(&a, &rows).await.unwrap();
    let q = [3.0, 1.0, 2.0];
    let mut want: Vec<(EmbKey, f32)> = s
        .nearest(&a, &q, 1000)
        .await
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .map(|k| {
            let v = rows.iter().find(|(r, _)| *r == k).map_or(vec![], |(_, v)| v.clone());
            (k, if v.is_empty() { f32::NAN } else { cosine(&q, &v) })
        })
        .filter(|(_, d)| !d.is_nan())
        .collect();
    want.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.cmp(&y.0)));
    let got = s.nearest(&a, &q, 5).await.unwrap();
    assert_eq!(got.len(), 5);
    for ((gk, gd), (wk, wd)) in got.iter().zip(&want) {
        assert_eq!(gk, wk);
        assert!((gd - wd).abs() < 1e-4, "{gd} vs {wd}");
    }
    // The other model sees none of these rows.
    s.insert(&b, &[(key(1), vec![0.0, 0.0, 0.0, 1.0])]).await.unwrap();
    assert_eq!(s.nearest(&b, &[0.0, 0.0, 0.0, 1.0], 10).await.unwrap().len(), 1);

    // Coverage rows.
    assert!(!s.rev_done("root", "g1", &a).await.unwrap());
    s.mark_rev("root", "g1", &a).await.unwrap();
    s.mark_rev("root", "g1", &a).await.unwrap();
    assert!(s.rev_done("root", "g1", &a).await.unwrap());
    assert!(!s.rev_done("root", "g1", &b).await.unwrap());
    assert!(!s.rev_done("other", "g1", &a).await.unwrap());

    // An insert of more than one commit group of rows keeps every row.
    let rows: Vec<(EmbKey, Vec<f32>)> = many.iter().map(|k| (*k, vec![1.0, 0.0, 0.0, 0.0])).collect();
    s.insert(&b, &rows).await.unwrap();
    assert!(s.absent_keys(&b, &many).await.unwrap().is_empty());
}
