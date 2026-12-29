//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	integ.rs
//	目的		:	積算の足し込み。計算は C++版の HsIntegAnal の AccumulateLine と同じ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::axis::TimeAxis;
use crate::data::{Channel, DataError, DataView};

// 続けて読むステップの数。全項目を読む間、記録値がキャッシュに残る大きさにする
const BLOCK_STEPS: i64 = 64;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	積算の1項目
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
	pub source: Option<Source<'a>>, // 積算するチャンネル。None なら何も足さない
	pub low: Option<f64>,           // 下限。これより小さい値と非数は、下限値にして足す
	pub high: Option<f64>,          // 上限。これより大きい値は、上限値にして足す
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	積算するチャンネルと、その表
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
	pub data: DataView<'a>,     // 表。rows があれば、行を1ステップとみなした表
	pub channel: Channel,       // チャンネル
	pub rows: Option<TimeAxis>, // 行の時間軸。あれば元の点だけを、始まる位置の区分に足す
}

impl Item<'_> {
	// 値を上下限に収める。VC6 の比較では、非数は下限より小さい
	#[inline(always)]
	fn limit(&self, x: f64) -> f64 {
		match (self.low, self.high) {
			(Some(low), _) if x < low || x.is_nan() || low.is_nan() => low,
			(_, Some(high)) if x > high => high,
			_ => x,
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [機能]	Steps の宣言、区分の切り替わり
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[derive(Clone, Copy, Debug)]
pub struct Steps<'a> {
	positions: &'a [i64], // 区分の開始位置。積算の開始位置から数える
	types: &'a [i32],     // 区分の番号。0 から
}

impl<'a> Steps<'a> {
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Steps::new
	// [機能]	区分の番号を確かめて、切り替わりの並びを作る
	// [引数]	positions	: 区分の開始位置。空なら区分ごとの積算をしない
	//			types		: 区分の番号。positions と同じ数
	//			rows		: 積算値の行の数。総計と区分の数の和
	// [戻値]	切り替わりの並び。数が合わないか、番号が範囲外なら BadRange
	// [備考]	位置は増える順でなくてもよい。C++版と同じく、1ステップに1つずつ切り替わる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn new(positions: &'a [i64], types: &'a [i32], rows: usize) -> Result<Self, DataError> {
		let type_ok = |&t: &i32| usize::try_from(t).is_ok_and(|t| t + 1 < rows);
		if rows == 0 || positions.len() != types.len() || !types.iter().all(type_ok) {
			return Err(DataError::BadRange);
		}
		Ok(Self { positions, types })
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	Steps::next_run
	// [機能]	top から続く、同じ区分の範囲を求める
	// [引数]	top			: 範囲の最初
	//			end			: 範囲の最後の次の上限。top より大きいこと
	//			switched	: 切り替えた回数。top で切り替わるなら 1 増やす
	// [戻値]	積算値の行の番号と、範囲の最後の次。行 0 は、区分ごとの積算をしないとき
	// [備考]	最初の開始位置より手前は、最初の区分に入る
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	fn next_run(&self, top: i64, end: i64, switched: &mut usize) -> (usize, i64) {
		if self.positions.get(*switched).is_some_and(|&pos| top >= pos) {
			*switched += 1;
		}
		let row = self
			.types
			.get(switched.saturating_sub(1))
			.map_or(0, |&t| t as usize + 1);
		let next = self
			.positions
			.get(*switched)
			.map_or(end, |&pos| pos.clamp(top + 1, end));
		(row, next)
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	add
// [機能]	続いたステップの値を、項目ごとに総計と区分へ足し込む
// [引数]	items		: 項目
//			start		: 積算の開始位置(表示位置)。範囲外の扱いは DataView::value と同じ
//			top			: 足し始めるステップ。start から数える
//			count		: ステップ数
//			correct		: true:遅れの補正をする
//			steps		: 区分の切り替わり
//			switched	: 区分を切り替えた回数。最初は 0 で、続きを足すときはそのまま渡す
//			sums		: 積算値。区分、項目の順に並び、区分 0 は総計
// [戻値]	引数が不正ならエラー(値は変えない)
// [備考]	行の時間軸のある項目は、1行を1点として足す。全部を足した後に scale_rows で時間の比を掛ける。
//			有効範囲の外の値も足す。項目ごとに位置の順に足すので、何回に分けて呼んでも結果は1ビットも変わらない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#[allow(clippy::too_many_arguments)]
pub fn add(
	items: &[Item],
	start: i64,
	top: i64,
	count: i64,
	correct: bool,
	steps: &Steps,
	switched: &mut usize,
	sums: &mut [f64],
) -> Result<(), DataError> {
	// 条件チェック=================================================================================
	let end = top.checked_add(count).ok_or(DataError::BadRange)?;
	let in_range = start.checked_add(top).is_some() && start.checked_add(end).is_some();
	let rows = steps.types.iter().map(|&t| t as usize + 2).max().unwrap_or(1);
	let needed = rows.checked_mul(items.len());
	if count < 0 || !in_range || *switched > steps.positions.len() || needed.is_none_or(|n| n > sums.len()) {
		return Err(DataError::BadRange);
	}
	items
		.iter()
		.filter_map(|item| item.source.as_ref())
		.try_for_each(|s| s.data.check_channel(&s.channel))?;

	// 同じ区分が続く範囲ごとの足し込み=============================================================
	let mut run_top = top;
	while run_top < end {
		let (row, run_end) = steps.next_run(run_top, end, switched);
		let run_start = run_top;
		while run_top < run_end {
			let n = BLOCK_STEPS.min(run_end - run_top);
			for (j, item) in items.iter().enumerate() {
				let Some(source) = &item.source else { continue };
				// 続けて読む位置と点数。行の時間軸があれば、始まる位置がこの範囲に入る行。最初に全部を足す
				let (pos, n) = match source.rows {
					None => (start + run_top, n),
					Some(rows) if run_top == run_start => {
						let from = rows.row_from(start + run_top);
						(from, rows.row_from(start + run_end) - from)
					}
					Some(_) => continue,
				};
				// 途中の値はローカル変数に写して、内側のループで更新する
				let part_index = row * items.len() + j;
				let (mut total, mut part) = (sums[j], sums[part_index]);
				source.data.for_each_any_value(&source.channel, pos, n, correct, |x| {
					let x = item.limit(x);
					total += x;
					part += x;
				});
				// 行 0 のときは part も総計なので、どちらを書いても同じ
				sums[part_index] = part;
				sums[j] = total;
			}
			run_top += n;
		}
	}
	Ok(())
}

// 行の時間軸のある項目の積算値に、1行の長さ(ステップ数)を掛ける。sums は、add で全部を足した後の積算値
pub fn scale_rows(items: &[Item], sums: &mut [f64]) {
	for line in sums.chunks_mut(items.len().max(1)) {
		for (item, sum) in items.iter().zip(line) {
			if let Some(rows) = item.source.and_then(|s| s.rows) {
				// C++版は 0 に足すので、-0 は +0 になる
				*sum = 0.0 + *sum * rows.steps_per_row();
			}
		}
	}
}
