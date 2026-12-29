//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	resample.rs
//	目的		:	周波数の変換(線形補間)。計算は C++版の CHsDataEdit::ChangeFreq と同じ
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use crate::data::{Channel, DataError, DataView};

// 続けて計算するステップの数。全チャンネルを読む間、記録値がキャッシュに残る大きさにする
const BLOCK: usize = 64;

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	resample
// [機能]	元のデータを直線で補間して、続いたステップの記録値を作る
// [引数]	data		: 元のデータ
//			channels	: チャンネル。変換の後も並びは同じ
//			ratio		: 元の周波数 / 変換後の周波数
//			top			: 変換後の最初のステップの番号
//			out			: 変換後の記録値。1ステップの大きさは元と同じ。最初は 0
// [戻値]	引数が不正ならエラー
// [備考]	元の行は double の位置で選び、補間の割合は float の位置から作る。元の行に重なる位置は、行をそのまま写す
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
pub fn resample(data: &DataView, channels: &[Channel], ratio: f32, top: i64, out: &mut [u8]) -> Result<(), DataError> {
	let size = data.step_size();
	let (Ok(last), Ok(top)) = (usize::try_from(data.abs_steps() - 1), usize::try_from(top)) else {
		return Err(DataError::BadRange);
	};
	if data.axis().is_some() || !out.len().is_multiple_of(size) || ratio <= 0.0 || !ratio.is_finite() {
		return Err(DataError::BadRange);
	}
	channels.iter().try_for_each(|ch| data.check_channel(ch))?;

	for (n, part) in out.chunks_mut(size * BLOCK).enumerate() {
		// 補間する行の番号と、前後の元の行、割合---------------------------------------------------
		let (mut rows, mut before, mut after) = ([0; BLOCK], [0; BLOCK], [0; BLOCK]);
		let mut weight = [0.0; BLOCK];
		let mut count = 0;
		for (row, line) in part.chunks_mut(size).enumerate() {
			let pos = f64::from(ratio) * (top + n * BLOCK + row) as f64;
			let (low, high) = (pos.floor(), pos.ceil());
			let step = (low as usize).min(last);
			if low == high {
				line.copy_from_slice(&data.raw()[step * size..][..size]);
				continue;
			}
			rows[count] = row;
			before[count] = step;
			after[count] = (high as usize).min(last);
			weight[count] = f64::from(pos as f32) - f64::from(low as f32);
			count += 1;
		}
		// チャンネルごとの補間---------------------------------------------------------------------
		let (mut v1, mut v2) = ([0.0; BLOCK], [0.0; BLOCK]);
		for ch in channels {
			data.read_steps(ch, &before[..count], &mut v1[..count]);
			data.read_steps(ch, &after[..count], &mut v2[..count]);
			let values = v1.iter().zip(&v2).zip(&weight).map(|((a, b), w)| a + (b - a) * w);
			ch.store(part, size, rows[..count].iter().copied().zip(values));
		}
	}
	Ok(())
}
