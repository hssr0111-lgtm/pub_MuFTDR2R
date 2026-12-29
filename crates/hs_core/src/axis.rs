//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	axis.rs
//	目的		:	周波数の違うグループの行と、共通の時間軸の位置の対応。計算は C++版の CHsDataGroup と同じ
//	作成		:	2026/12/29	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::data::DataError;

const SNAP_EPSILON: f64 = 1.0e-6; // 半点ちょうどの丸め誤差の余裕 [ステップ]
const AXIS_MAX: f64 = 1.0e15; // 周波数の比と、ずれ(ステップ)の上限
const POS_LIMIT: i64 = i64::MAX / 4; // 位置の上限。これを超える始まりは丸める

//---------------------------------------------------------------------------------------------------------------------
//	目的:	グループの時間軸。行 i は、位置 floor(offset + i × num / den + 0.5 + 1e-6) から次の行の手前まで続く
//---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeAxis {
	num: f64,    // 共通の時間軸の周波数
	den: f64,    // このグループの周波数(num と同じ単位)
	offset: f64, // ずれ [共通の時間軸のステップ]
	rows: i64,   // 行の数。1 以上
}

impl TimeAxis {
	// 扱える値なら時間軸を作る。条件は C++版の CHsDataGroup::SetAxis と HsGroupsCover と同じ
	pub fn new(num: f64, den: f64, offset: f64, rows: i64) -> Result<Self, DataError> {
		let rate_ok = den > 0.0 && num.is_finite() && num >= den && num / den <= AXIS_MAX;
		if !rate_ok || offset.is_nan() || offset.abs() > AXIS_MAX || rows < 1 {
			return Err(DataError::BadLayout);
		}
		// 最初の行より前の位置はない(HsGroupsCover の条件)
		let axis = Self { num, den, offset, rows };
		if axis.row_start(0) > 0 {
			return Err(DataError::BadLayout);
		}
		Ok(axis)
	}

	pub fn rows(&self) -> i64 {
		self.rows
	}

	// 1行の長さ [共通の時間軸のステップ]
	pub fn steps_per_row(&self) -> f64 {
		self.num / self.den
	}

	// 行の始まる位置。負もある。行の数以上なら、行が続くとした位置
	pub fn row_start(&self, row: i64) -> i64 {
		let row = row as f64;
		let steps = if self.num == self.den {
			row
		} else {
			row * self.num / self.den
		};
		let pos = (self.offset + steps + 0.5 + SNAP_EPSILON).floor();
		(pos as i64).clamp(-POS_LIMIT, POS_LIMIT)
	}

	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	// [関数]	TimeAxis::row_at
	// [機能]	位置の行を求める
	// [引数]	pos	: 共通の時間軸の位置
	// [戻値]	始まる位置が pos 以下の最大の行。0 以上 rows 未満に丸める
	// [備考]	逆算で見当を付けてから、row_start の定義に合わせて前後を調べる
	//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
	pub fn row_at(&self, pos: i64) -> i64 {
		let guess = (pos as f64 + 0.5 - self.offset) * self.den / self.num;
		let mut row = (guess as i64).clamp(0, self.rows - 1);
		while row > 0 && self.row_start(row) > pos {
			row -= 1;
		}
		while row < self.rows - 1 && self.row_start(row + 1) <= pos {
			row += 1;
		}
		row
	}

	// 始まる位置が pos 以上の最初の行。なければ rows。位置 0 より前に始まる行は、位置 0 に始まるとみなす
	pub fn row_from(&self, pos: i64) -> i64 {
		if pos <= 0 {
			0
		} else if self.row_start(self.rows - 1) >= pos {
			self.row_at(pos - 1) + 1
		} else {
			self.rows
		}
	}
}
