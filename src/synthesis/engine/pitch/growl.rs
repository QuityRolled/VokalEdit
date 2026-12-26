use crate::synthesis::{score::PreparedPhrase,stages::f0::PitchResult,voice::Result};

/// Growl v2 is applied to the synthesized PCM output, not to the pitch clock.
/// This stage intentionally leaves the sung pitch unchanged so growl keeps the
/// original pitch period while adding its subharmonic drive at the output.
pub(in crate::synthesis::engine) fn apply(_phrase:&PreparedPhrase,_pitch:&mut PitchResult,_frames:std::ops::Range<usize>)->Result<()> {
    Ok(())
}
