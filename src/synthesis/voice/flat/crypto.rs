use super::super::{Result,VoiceError};

// Shared by every platform so encrypted Flat archives decode identically on Windows and elsewhere.
const KEY:[u8;32]=[0x9a,0xce,0x85,0xbf,0x9f,0x6e,0x4c,0xde,0x2f,0x5a,0xd2,0xff,0xf3,0x8b,0xeb,0xcf,
    0x8e,0x85,0x36,0x87,0x49,0xf2,0x94,0xe9,0xef,0x99,0xc1,0xd7,0x54,0x28,0x12,0xfe];

#[cfg(windows)]
pub(super) fn decode(iv:&[u8],input:&[u8])->Result<Vec<u8>> {
    use std::{ffi::c_void,ptr::{null,null_mut}};
    type Handle=*mut c_void;
    #[link(name="bcrypt")]
    unsafe extern "system" {
        fn BCryptOpenAlgorithmProvider(out:*mut Handle,id:*const u16,provider:*const u16,flags:u32)->i32;
        fn BCryptSetProperty(handle:Handle,name:*const u16,value:*const u8,size:u32,flags:u32)->i32;
        fn BCryptGenerateSymmetricKey(handle:Handle,key:*mut Handle,object:*mut u8,object_size:u32,secret:*const u8,secret_size:u32,flags:u32)->i32;
        fn BCryptDecrypt(handle:Handle,input:*const u8,size:u32,padding:*const c_void,iv:*mut u8,iv_size:u32,output:*mut u8,capacity:u32,written:*mut u32,flags:u32)->i32;
        fn BCryptDestroyKey(key:Handle)->i32;
        fn BCryptCloseAlgorithmProvider(handle:Handle,flags:u32)->i32;
    }
    struct Key(Handle);impl Drop for Key {fn drop(&mut self) {unsafe {BCryptDestroyKey(self.0);}}}
    struct Provider(Handle);impl Drop for Provider {fn drop(&mut self) {unsafe {BCryptCloseAlgorithmProvider(self.0,0);}}}
    fn check(status:i32)->Result<()> {if status<0 {Err(VoiceError::new(format!("Flat archive decryption failed ({status:#x})")))}else{Ok(())}}
    let wide=|text:&str|text.encode_utf16().chain([0]).collect::<Vec<_>>();
    if iv.len()!=16 || input.is_empty() || !input.len().is_multiple_of(16) || input.len()>512*1024*1024 {return Err(VoiceError::new("Invalid encrypted Flat archive"));}
    let mut handle=null_mut();
    unsafe {check(BCryptOpenAlgorithmProvider(&mut handle,wide("AES").as_ptr(),null(),0))?;}
    let provider=Provider(handle);
    let mode=wide("ChainingModeCBC");
    unsafe {check(BCryptSetProperty(provider.0,wide("ChainingMode").as_ptr(),mode.as_ptr().cast(),(mode.len()*2) as u32,0))?;}
    let mut key=null_mut();
    unsafe {check(BCryptGenerateSymmetricKey(provider.0,&mut key,null_mut(),0,KEY.as_ptr(),32,0))?;}
    let key=Key(key);let mut output=vec![0;input.len()];let mut iv=iv.to_vec();let mut written=0;
    unsafe {check(BCryptDecrypt(key.0,input.as_ptr(),input.len() as u32,null(),iv.as_mut_ptr(),16,output.as_mut_ptr(),output.len() as u32,&mut written,1))?;}
    output.truncate(written as usize);Ok(output)
}

#[cfg(not(windows))]
pub(super) fn decode(iv:&[u8],input:&[u8])->Result<Vec<u8>> {
    use aes::cipher::{BlockModeDecrypt,KeyIvInit,block_padding::Pkcs7};
    type Aes256CbcDec=cbc::Decryptor<aes::Aes256>;
    if iv.len()!=16 || input.is_empty() || !input.len().is_multiple_of(16) || input.len()>512*1024*1024 {return Err(VoiceError::new("Invalid encrypted Flat archive"));}
    let iv:[u8;16]=iv.try_into().map_err(|_|VoiceError::new("Invalid encrypted Flat archive"))?;
    Aes256CbcDec::new(&KEY.into(),&iv.into())
        .decrypt_padded_vec::<Pkcs7>(input)
        .map_err(|_|VoiceError::new("Flat archive decryption failed (corrupt data or wrong key)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // AES-256-CBC with the Flat key and IV 00112233445566778899aabbccddeeff, PKCS#7 padded.
    const IV:&str="00112233445566778899aabbccddeeff";
    const CIPHERTEXT:&str="9073d316d2e93bf39b6db1588f1e20be4d446c813cd5e6fd3013651047564c20a511778c55f9a0445eeb2dfb3355a58b173898d6d042dfad8c173c2b8e01dc4d4cf24cfd6339280bb1f1d13932b771e04c96d3b6a40045e3c5a104fb0280d7d7";
    const PLAINTEXT:&[u8]=br#"{"name":"Teto Fixture","version":"200","language":"japanese","vendor":"Fixture"}"#;

    fn hex(text:&str)->Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i+2],16).unwrap())
            .collect()
    }

    #[test]
    fn decodes_known_encrypted_flat_fixture() {
        let decoded=decode(&hex(IV),&hex(CIPHERTEXT)).unwrap();
        assert_eq!(decoded,PLAINTEXT);
    }

    #[test]
    fn decodes_full_pkcs7_padding_block() {
        // "0123456789abcdef" is 16 bytes, so PKCS#7 adds a complete padding block.
        let decoded=decode(&hex(IV),&hex("a3ad94a22dff1c5318b2754d583dde183cf2f11c2baba839103e0e7fd76f8be9")).unwrap();
        assert_eq!(decoded,b"0123456789abcdef");
    }

    #[test]
    fn rejects_invalid_encrypted_flat_input_and_padding() {
        let iv=hex(IV);
        for (iv,input) in [
            (vec![0;15],hex(CIPHERTEXT)),
            (iv.clone(),Vec::new()),
            (iv.clone(),vec![0;17]),
            (iv.clone(),hex("976f9f54304a94efc3b2cdedddab5491")),
        ] {
            let error=decode(&iv,&input).unwrap_err().to_string();
            assert!(error.contains("Flat archive"),"{error}");
            assert!(!error.contains("platform"),"{error}");
        }
    }
}
