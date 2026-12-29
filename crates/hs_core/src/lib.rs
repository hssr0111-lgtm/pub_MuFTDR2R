//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（データ・計算）
//	ファイル名	:	lib.rs
//	目的		:	画面に依存しないデータ処理。unsafe は使わない
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
#![forbid(unsafe_code)]

pub mod autoline;
pub mod axis;
pub mod codec;
pub mod data;
pub mod decimate;
pub mod fft;
pub mod filter;
pub mod hist;
pub mod integ;
pub mod resample;
pub mod stat;
