//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	stat.rs
//	目的		:	統計と区間の指定の試験
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::data::{Channel, DataError, DataType, DataView};
use hs_core::stat::{self, Part, Segment, StatValues};

// 換算なしの U8 のチャンネル
fn channel(offset: usize, delay: i64) -> Channel {
	Channel {
		data_type: DataType::U8,
		offset,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: -1.0,
		max_limit: 200.0,
		delay,
	}
}

// 1チャンネルの統計と点数
fn calc(data: &DataView, ch: Channel, pos: i64, steps: i64, correct: bool) -> (StatValues, i64) {
	let (mut value, mut count) = ([StatValues::EMPTY], [0]);
	let part = Part {
		data: *data,
		pos,
		steps,
	};
	stat::add(&[part], |_| Some((0, ch)), correct, &mut value, &mut count).unwrap();
	stat::finish(&mut value[0], count[0]);
	(value[0], count[0])
}

// 手で計算した値と一致する。有効範囲の外の値は数えない
#[test]
fn known_values() {
	let raw = [2u8, 4, 4, 4, 5, 5, 7, 9, 250];
	let data = DataView::new(&raw, 1, 9, 9).unwrap();
	let (v, n) = calc(&data, channel(0, 0), 0, 9, true);
	assert_eq!((n, v.avg, v.min, v.max, v.sum, v.sum2), (8, 5.0, 2.0, 9.0, 40.0, 232.0));
	assert_eq!(v.stdev, (32.0f64 / 7.0).sqrt());
	// 1点と 0点の特別な値
	let (v, n) = calc(&data, channel(0, 0), 7, 1, true);
	assert_eq!((n, v.avg, v.stdev), (1, 9.0, f64::MIN));
	let (v, n) = calc(&data, channel(0, 0), 8, 1, true);
	assert!(n == 0 && v.avg.is_nan() && v.min == f64::MAX && v.max == f64::MIN && v.stdev == f64::MIN);
}

// 範囲外の位置は、GetData と同じステップに丸める
#[test]
fn out_of_range_positions() {
	let raw = [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9];
	// 遅れの最大が +2 と -3 のデータ。使えるのは 5 ステップ
	let data = DataView::new(&raw, 1, 10, 5).unwrap();
	let at = |delay, pos, correct| data.value(&channel(0, delay), pos, correct).unwrap();
	assert_eq!(
		[at(0, -1, true), at(0, 4, true), at(0, 5, true), at(0, 99, true)],
		[4.0; 4]
	);
	assert_eq!(
		[at(2, 0, true), at(2, 4, true), at(2, 5, true), at(2, -7, true)],
		[2.0, 6.0, 6.0, 6.0]
	);
	assert_eq!(
		[at(-3, 0, true), at(-3, 2, true), at(-3, 3, true), at(-3, -1, true)],
		[9.0, 9.0, 0.0, 1.0]
	);
	assert_eq!([at(2, -1, false), at(2, 0, false), at(2, 10, false)], [9.0, 0.0, 9.0]);
	assert_eq!([at(0, i64::MIN, true), at(0, i64::MAX, true)], [4.0, 4.0]);
	// 遅れの幅がデータより長いと、使えるステップ数は負になる
	let data = DataView::new(&raw, 1, 10, -4).unwrap();
	assert_eq!(data.value(&channel(0, 0), 3, true), Some(9.0));
	// データがなければ、どこも無効
	let data = DataView::new(&[], 1, 0, 0).unwrap();
	assert_eq!(calc(&data, channel(0, 0), 0, 5, true).1, 0);
}

// 分けて足しても、続けて読んでも、1点ずつ足したものと1ビットも違わない
#[test]
fn split_is_identical() {
	let raw: Vec<u8> = (0..3000u32).map(|i| (i * i % 251) as u8).collect();
	let data = DataView::new(&raw, 3, 1000, 980).unwrap();
	let channels = [0, 7, -13].map(|delay| Channel {
		scale_a: 0.1,
		scale_b: -3.7,
		..channel(1, delay)
	});
	for correct in [true, false] {
		for (pos, steps) in [(-20, 1100), (0, 980), (3, 64), (5, 65), (970, 40)] {
			let mut naive = [StatValues::EMPTY; 3];
			let mut naive_count = [0; 3];
			for (i, ch) in channels.iter().enumerate() {
				for x in (pos..pos + steps).filter_map(|p| data.value(ch, p, correct)) {
					naive[i].sum += x;
					naive[i].sum2 += x * x;
					naive[i].min = naive[i].min.min(x);
					naive[i].max = naive[i].max.max(x);
					naive_count[i] += 1;
				}
			}
			for chunk in [1, 7, 64, 5000] {
				let (mut values, mut counts) = ([StatValues::EMPTY; 3], [0; 3]);
				let mut top = pos;
				while top < pos + steps {
					let n = chunk.min(pos + steps - top);
					let part = Part {
						data,
						pos: top,
						steps: n,
					};
					stat::add(&[part], |i| Some((0, channels[i])), correct, &mut values, &mut counts).unwrap();
					top += n;
				}
				assert_eq!((values, counts), (naive, naive_count));
			}
		}
	}
}

// 区間の指定。範囲外の区間は飛ばす
#[test]
fn segments() {
	let seg = |start, range| Segment { start, range };
	let lines = [0, 10, 95, i64::MIN, i64::MAX];
	assert_eq!(
		stat::from_lines(100, &lines, 2, 5).collect::<Vec<_>>(),
		[seg(2, 5), seg(12, 5)]
	);
	assert_eq!(stat::from_lines(100, &lines, 0, 5).count(), 3);
	assert_eq!(stat::from_lines(100, &lines, 0, -1).count(), 0);

	let lines = [0, 10, 5, 40, 101];
	assert_eq!(
		stat::between_lines(100, &lines, false).collect::<Vec<_>>(),
		[seg(0, 10), seg(5, 35)]
	);
	assert_eq!(
		stat::between_lines(100, &lines, true).collect::<Vec<_>>(),
		[seg(0, 10), seg(5, 35)]
	);
	assert_eq!(
		stat::between_lines(100, &[3, 4, 9, 9], true).collect::<Vec<_>>(),
		[seg(3, 1), seg(9, 0)]
	);
	assert_eq!(
		stat::between_lines(100, &[3], false).count() + stat::between_lines(100, &[], true).count(),
		0
	);

	let parts = [(0, 10), (10, 20), (-5, 1)];
	let result: Vec<_> = stat::multi(100, &[0, 70], 1, parts.into_iter()).collect();
	assert_eq!(result, [seg(1, 10), seg(11, 20), seg(71, 10), seg(66, 1)]);

	let split = |start, end, range| stat::split_positions(start, end, range).map(|i| i.collect::<Vec<_>>());
	assert_eq!(split(0, 30, 10), Some(vec![0, 10]));
	assert_eq!(split(0, 31, 10), Some(vec![0, 10, 20]));
	assert_eq!(split(25, 30, 10), Some(vec![]));
	assert_eq!(
		[
			split(-1, 30, 10),
			split(0, 30, 0),
			split(0, 5, 10),
			split(0, i64::MAX, 1)
		],
		[None, None, None, None]
	);

	assert_eq!(stat::conditions(-1, 20, 10.0), [4294967295.0, 20.0, 429496729.5, 2.0]);
}

// 不正な引数はエラーになり、値を変えない
#[test]
fn bad_arguments() {
	let raw = [1u8; 10];
	let data = DataView::new(&raw, 1, 10, 10).unwrap();
	let good = channel(0, 0);
	let (mut values, mut counts) = ([StatValues::EMPTY; 2], [0; 2]);
	let mut call = |channels: &[Channel], pos, steps| {
		let channel = |i| channels.get(i).map(|&ch| (0, ch));
		stat::add(&[Part { data, pos, steps }], channel, true, &mut values, &mut counts)
	};
	assert_eq!(call(&[good, good], 0, -1), Err(DataError::BadRange));
	assert_eq!(call(&[good, good], i64::MAX, 1), Err(DataError::BadRange));
	assert_eq!(call(&[good], 0, 1), Err(DataError::BadChannel));
	assert_eq!(call(&[good, channel(1, 0)], 0, 1), Err(DataError::BadChannel));
	let part = Part { data, pos: 0, steps: 1 };
	assert_eq!(
		stat::add(&[part], |_| Some((1, good)), true, &mut values[..1], &mut counts[..1]),
		Err(DataError::BadChannel)
	);
	assert_eq!((values, counts), ([StatValues::EMPTY; 2], [0; 2]));
}
