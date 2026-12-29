//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	hist.rs
//	目的		:	2次元頻度の集計。計算は C++版の HsHist2D の HsCalcHist2D と同じ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::axis::TimeAxis;
use crate::data::{Channel, DataError, DataView, ftol_int};

// 続けて読むステップの数
const BLOCK: usize = 256;

//---------------------------------------------------------------------------------------------------------------------
//	目的:	1軸の区分
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub struct Axis<'a> {
	pub data: DataView<'a>,     // チャンネルの表
	pub channel: Channel,       // 数えるチャンネル
	pub rows: Option<TimeAxis>, // 数える番号が、ほかの表の行の番号のとき、その表の時間軸。行の始まる位置の値を読む
	pub from: f64,              // 範囲の下限
	pub to: f64,                // 範囲の上限
	pub tick: f64,              // 区分の幅
	pub bins: i32,              // 区分の数
}

impl Axis<'_> {
	// 値の区分の番号。上限と等しい値は、区分の数と同じ番号になり得る
	#[inline(always)]
	fn index(&self, x: f64) -> i32 {
		if x > self.to {
			self.bins - 1
		} else if x >= self.from {
			ftol_int((x - self.from) / self.tick)
		} else {
			0
		}
	}

	// 続いた番号の値を読む(遅れ補正あり)
	fn read(&self, top: i64, out: &mut [f64]) {
		match self.rows {
			None => self.data.read(&self.channel, top, true, out),
			Some(rows) => {
				for (i, x) in (top..).zip(out) {
					self.data
						.read(&self.channel, rows.row_start(i).max(0), true, std::slice::from_mut(x));
				}
			}
		}
	}
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	add
// [機能]	続いたステップの2つのチャンネルの値を、区分ごとに数える(遅れ補正あり)
// [引数]	x		: X軸(列)
//			y		: Y軸(行)
//			pos		: 最初の表示位置。周波数の違うグループの行で数えるときは、行の番号
//			steps	: ステップ数
//			counts	: 度数。行ごとに列の順
// [戻値]	引数が不正ならエラー(度数は変えない)
// [備考]	旧版と同じく、列の番号が範囲外でも、配列内なら隣の行に数える。配列の外になる点は数えない
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn add(x: &Axis, y: &Axis, pos: i64, steps: i64, counts: &mut [u32]) -> Result<(), DataError> {
	let cells = i64::from(x.bins).checked_mul(y.bins.into());
	if steps < 0 || pos.checked_add(steps).is_none() || x.bins < 1 || y.bins < 1 || cells != Some(counts.len() as i64)
	{
		return Err(DataError::BadRange);
	}
	x.data.check_channel(&x.channel)?;
	y.data.check_channel(&y.channel)?;
	if x.data.abs_steps() == 0 || y.data.abs_steps() == 0 {
		return Ok(());
	}
	let (mut xs, mut ys) = ([0.0; BLOCK], [0.0; BLOCK]);
	let end = pos + steps;
	let mut top = pos;
	while top < end {
		let n = (end - top).min(BLOCK as i64) as usize;
		x.read(top, &mut xs[..n]);
		y.read(top, &mut ys[..n]);
		for (&vx, &vy) in xs[..n].iter().zip(&ys[..n]) {
			if x.channel.is_valid(vx) && y.channel.is_valid(vy) {
				let k = i64::from(y.index(vy)) * i64::from(x.bins) + i64::from(x.index(vx));
				if let Some(count) = usize::try_from(k).ok().and_then(|k| counts.get_mut(k)) {
					*count = count.wrapping_add(1);
				}
			}
		}
		top += n as i64;
	}
	Ok(())
}
