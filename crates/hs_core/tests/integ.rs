//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	integ.rs
//	目的		:	積算の足し込みの試験
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::data::{Channel, DataError, DataType, DataView};
use hs_core::integ::{self, Item, Source, Steps};

// 換算なしのチャンネル。有効範囲は、有限の値の全部
fn channel(data_type: DataType, delay: i64) -> Channel {
	Channel {
		data_type,
		offset: 0,
		bit: 0,
		scale_a: 1.0,
		scale_b: 0.0,
		min_limit: f64::MIN,
		max_limit: f64::MAX,
		delay,
	}
}

// 上下限のない項目
fn item(data: DataView, channel: Channel) -> Item {
	Item {
		source: Some(Source {
			data,
			channel,
			rows: None,
		}),
		low: None,
		high: None,
	}
}

// 分けずに足す
fn sum(items: &[Item], start: i64, count: i64, steps: &Steps, rows: usize) -> Vec<f64> {
	let (mut sums, mut switched) = (vec![0.0; rows * items.len()], 0);
	integ::add(items, start, 0, count, true, steps, &mut switched, &mut sums).unwrap();
	sums
}

// C++版と同じ手順で、1ステップずつ足したもの
fn naive(items: &[Item], start: i64, count: i64, pos: &[i64], types: &[i32], rows: usize) -> Vec<f64> {
	let n = items.len();
	let mut sums = vec![0.0; rows * n];
	let (mut index, mut change, mut row) = (0, pos[0], types[0] as usize + 1);
	for y in 0..count {
		if y >= change {
			row = types[index] as usize + 1;
			if index < pos.len() - 1 {
				index += 1;
				change = pos[index];
			}
		}
		for (j, item) in items.iter().enumerate() {
			let Some(Source { data, channel: ch, .. }) = item.source else {
				continue;
			};
			let mut x = data.value(&ch, start + y, true).unwrap();
			if !(x > ch.min_limit && x < ch.max_limit) {
				continue;
			}
			if item.low.is_some_and(|low| x < low) {
				x = item.low.unwrap();
			} else if item.high.is_some_and(|high| x > high) {
				x = item.high.unwrap();
			}
			sums[j] += x;
			sums[row * n + j] += x;
		}
	}
	sums
}

// 手で計算した値と一致する
#[test]
fn known_values() {
	let raw = [1u8, 2, 3, 4, 5, 6, 7, 8];
	let data = DataView::new(&raw, 1, 8, 8).unwrap();
	let ch = channel(DataType::U8, 0);
	let limited = Item {
		low: Some(2.5),
		high: Some(6.5),
		..item(data, ch)
	};
	let missing = Item {
		source: None,
		..limited
	};
	// 総計だけ
	let none = Steps::new(&[], &[], 1).unwrap();
	assert_eq!(
		sum(&[item(data, ch), limited, missing], 0, 8, &none, 1),
		[36.0, 2.5 * 2.0 + 18.0 + 6.5 * 2.0, 0.0]
	);
	// 最初の開始位置より手前は最初の区分。同じ区分に戻ってもよい
	let steps = Steps::new(&[2, 3, 6], &[0, 1, 0], 4).unwrap();
	assert_eq!(sum(&[item(data, ch)], 0, 8, &steps, 4), [36.0, 21.0, 15.0, 0.0]);
	// 増える順でない位置は、1ステップに1つずつ切り替わる
	let steps = Steps::new(&[3, 0, 0], &[0, 1, 2], 4).unwrap();
	assert_eq!(sum(&[item(data, ch)], 0, 8, &steps, 4), [36.0, 10.0, 5.0, 21.0]);
}

// 有効範囲の外の値は足さず、上下限の置き換えもしない。1点もなければ 0
#[test]
fn outside_of_range_is_missing() {
	let raw = [1u8, 2, 3, 4, 5, 6, 7, 8];
	let data = DataView::new(&raw, 1, 8, 8).unwrap();
	let ch = Channel {
		min_limit: 2.0,
		max_limit: 7.0,
		..channel(DataType::U8, 0)
	};
	let limited = Item {
		low: Some(3.5),
		high: Some(5.5),
		..item(data, ch)
	};
	let empty = item(
		data,
		Channel {
			min_limit: 100.0,
			max_limit: 200.0,
			..ch
		},
	);
	let steps = Steps::new(&[0, 4], &[0, 1], 3).unwrap();
	assert_eq!(
		sum(&[item(data, ch), limited, empty], 0, 8, &steps, 3),
		[18.0, 3.5 + 4.0 + 5.0 + 5.5, 0.0, 7.0, 7.5, 0.0, 11.0, 10.5, 0.0]
	);
}

// 非数と無限大は足さない。下限が非数なら、有効な値は非数になる
#[test]
fn not_a_number() {
	let raw: Vec<u8> = [1.0, f64::NAN, f64::INFINITY]
		.iter()
		.flat_map(|x: &f64| x.to_le_bytes())
		.collect();
	let data = DataView::new(&raw, 8, 3, 3).unwrap();
	let base = item(data, channel(DataType::R64, 0));
	let none = Steps::new(&[], &[], 1).unwrap();
	let (low, high) = (Some(-5.0), Some(10.0));
	let result = sum(
		&[
			Item { low, high, ..base },
			Item { high, ..base },
			Item {
				low: Some(f64::NAN),
				..base
			},
		],
		0,
		3,
		&none,
		1,
	);
	assert_eq!(result[..2], [1.0, 1.0]);
	assert!(result[2].is_nan());
}

// どこで分けて足しても、1ステップずつ足したものと1ビットも違わない
#[test]
fn split_is_identical() {
	let raw: Vec<u8> = (0..1000u32).map(|i| (i * i % 251) as u8).collect();
	let data = DataView::new(&raw, 1, 1000, 980).unwrap();
	let items = [0, 7, -13].map(|delay| Item {
		low: (delay != 0).then_some(1.3),
		high: (delay != 7).then_some(17.7),
		..item(
			data,
			Channel {
				scale_a: 0.1,
				scale_b: -3.7,
				..channel(DataType::U8, delay)
			},
		)
	});
	let cases: [(&[i64], &[i32]); 4] = [
		(&[0], &[2]),
		(&[10, 74, 75, 300], &[0, 2, 1, 0]),
		(&[64, 64, 1, 500, 2], &[0, 1, 2, 0, 1]),
		(&[-5, 5000], &[1, 0]),
	];
	for (pos, types) in cases {
		let steps = Steps::new(pos, types, 4).unwrap();
		for (start, count) in [(0, 980), (3, 65), (900, 150), (-10, 30)] {
			let expected = naive(&items, start, count, pos, types, 4);
			for chunk in [1, 7, 64, 5000] {
				let (mut sums, mut switched) = (vec![0.0; 12], 0);
				let mut top = 0;
				while top < count {
					let n = chunk.min(count - top);
					integ::add(&items, start, top, n, true, &steps, &mut switched, &mut sums).unwrap();
					top += n;
				}
				assert_eq!(sums, expected, "{pos:?} {start} {count} {chunk}");
			}
		}
	}
}

// 不正な引数はエラーになり、値を変えない
#[test]
fn bad_arguments() {
	assert_eq!(Steps::new(&[0, 1], &[0], 4).unwrap_err(), DataError::BadRange);
	assert_eq!(Steps::new(&[0], &[3], 4).unwrap_err(), DataError::BadRange);
	assert_eq!(Steps::new(&[0], &[-1], 4).unwrap_err(), DataError::BadRange);
	assert_eq!(Steps::new(&[], &[], 0).unwrap_err(), DataError::BadRange);

	let raw = [1u8; 10];
	let data = DataView::new(&raw, 1, 10, 10).unwrap();
	let good = item(data, channel(DataType::U8, 0));
	let bad = item(data, channel(DataType::U16, 0));
	let steps = Steps::new(&[0], &[1], 3).unwrap();
	let mut sums = [0.0; 6];
	let mut call = |items: &[Item], start, top, count, mut switched: usize| {
		integ::add(items, start, top, count, true, &steps, &mut switched, &mut sums)
	};
	assert_eq!(call(&[good], 0, 0, -1, 0), Err(DataError::BadRange));
	assert_eq!(call(&[good], 0, i64::MAX, 1, 0), Err(DataError::BadRange));
	assert_eq!(call(&[good], i64::MAX, 0, 1, 0), Err(DataError::BadRange));
	assert_eq!(call(&[good], 0, 0, 1, 2), Err(DataError::BadRange));
	assert_eq!(call(&[good; 3], 0, 0, 1, 0), Err(DataError::BadRange));
	assert_eq!(call(&[good, bad], 0, 0, 1, 0), Err(DataError::BadChannel));
	assert_eq!(sums, [0.0; 6]);
}
