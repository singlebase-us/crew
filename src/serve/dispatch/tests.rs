use super::*;
use std::sync::mpsc;
use std::time::Duration;

/// 线程都被占着、队列也满了：下一个任务被还回来（调用方据此回 503，带 hint）。
#[test]
fn full_read_queue_is_503_with_hint() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Mutex::new(gate_rx);
    let (started_tx, started_rx) = mpsc::channel::<usize>();
    let pool = Pool::new(2, 3, "test-pool", move |job: usize| {
        let _ = started_tx.send(job);
        // 卡住，直到测试放行：模拟卡在 hc 上的读请求。
        let _ = gate.lock().unwrap().recv();
    });
    // 两个线程各拿走一个任务……
    pool.submit(0).unwrap();
    pool.submit(1).unwrap();
    for _ in 0..2 {
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    // ……队列再排 3 个，第 6 个被还回来。
    for job in 2..5 {
        pool.submit(job).unwrap();
    }
    assert_eq!(pool.submit(5), Err(5));

    let reply = busy().into_response();
    assert_eq!(reply.status_code().0, 503);
    let mut body = String::new();
    std::io::Read::read_to_string(&mut reply.into_reader(), &mut body).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({
            "error": "crew serve has too many requests waiting",
            "hint": "crew serve is busy; retry in a moment",
        })
    );

    // 放行之后排着的任务照样做完，`finish` 等它们。
    for _ in 0..5 {
        gate_tx.send(()).unwrap();
    }
    pool.finish();
    // 读池有两条线程，各自取完任务后才报「开始」，报到的先后不一定是出队顺序；读池也不承诺顺序
    // （PLAN §4.27 只要求写线程按到达顺序，见 `single_worker_runs_jobs_in_order_without_overlap`）。
    // 这里只断言保证了的：排进队的都做了、各一次，被还回来的那个没做。
    let mut done: Vec<usize> = started_rx.try_iter().collect();
    done.sort_unstable();
    assert_eq!(done, [2, 3, 4], "排进队的任务都做完、各一次，被拒的没做");
}

/// 一个线程的池（写线程）：任务严格按提交顺序、一个接一个跑。
#[test]
fn single_worker_runs_jobs_in_order_without_overlap() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    let pool = Pool::new(1, 16, "test-writer", move |job: usize| {
        seen.lock().unwrap().push(format!("start {job}"));
        std::thread::sleep(Duration::from_millis(20));
        seen.lock().unwrap().push(format!("end {job}"));
    });
    for job in 0..3 {
        pool.submit(job).unwrap();
    }
    pool.finish();
    assert_eq!(
        *log.lock().unwrap(),
        ["start 0", "end 0", "start 1", "end 1", "start 2", "end 2"]
    );
}

/// 写线程同样是有界队列（ADR 0002 决定 1）：唯一的写线程被占着、写队列也排满了，下一个写请求被
/// 还回来（调用方回 503，hint 同读队列）。
#[test]
fn full_write_queue_is_503_with_hint() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let gate = Mutex::new(gate_rx);
    let (started_tx, started_rx) = mpsc::channel::<usize>();
    let pool = Pool::new(1, WRITE_QUEUE, "test-writer-full", move |job: usize| {
        let _ = started_tx.send(job);
        let _ = gate.lock().unwrap().recv();
    });
    pool.submit(0).unwrap();
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    for job in 1..=WRITE_QUEUE {
        pool.submit(job).unwrap();
    }
    assert_eq!(pool.submit(WRITE_QUEUE + 1), Err(WRITE_QUEUE + 1));
    assert_eq!(busy().into_response().status_code().0, 503);
    for _ in 0..=WRITE_QUEUE {
        gate_tx.send(()).unwrap();
    }
    pool.finish();
}
