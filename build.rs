use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app_icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let ico_path = PathBuf::from("assets/app_icon.ico");
    let ico_bytes = match fs::read(&ico_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            println!("cargo:warning=No se pudo leer assets/app_icon.ico: {err}");
            return;
        }
    };

    let res_bytes = match build_win32_icon_res(&ico_bytes) {
        Ok(bytes) => bytes,
        Err(err) => {
            println!("cargo:warning=No se pudo generar recurso Win32 desde assets/app_icon.ico: {err}");
            return;
        }
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res_path = out_dir.join("app_icon.res");
    fs::write(&res_path, res_bytes).expect("No se pudo escribir app_icon.res");

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // MSVC link.exe natively accepts .res files and embeds them via cvtres into .rsrc.
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}

/// Converts a standard Windows `.ico` file directly into a 32-bit Win32 `.res` resource file
/// containing `RT_ICON` entries (IDs `1..=N`) and `RT_GROUP_ICON` (ID `1`), with zero external tools.
fn build_win32_icon_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 {
        return Err("archivo .ico truncado".into());
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let res_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || res_type != 1 || count == 0 {
        return Err("cabecera ICONDIR inválida".into());
    }

    let dir_end = 6 + count * 16;
    if ico.len() < dir_end {
        return Err("tabla ICONDIRENTRY truncada".into());
    }

    let mut res = Vec::with_capacity(ico.len() + 512);

    // 32-byte null header marking a 32-bit Win32 .res file
    push_res_entry(&mut res, 0, 0, 0, 0, &[]);

    let mut group_icon = Vec::with_capacity(6 + count * 14);
    group_icon.extend_from_slice(&0u16.to_le_bytes());
    group_icon.extend_from_slice(&1u16.to_le_bytes());
    group_icon.extend_from_slice(&(count as u16).to_le_bytes());

    for i in 0..count {
        let entry_off = 6 + i * 16;
        let entry = &ico[entry_off..entry_off + 16];
        let bytes_in_res = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let img_off = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let img_end = img_off
            .checked_add(bytes_in_res)
            .ok_or_else(|| "desbordamiento en offset de imagen".to_string())?;
        if img_end > ico.len() {
            return Err(format!("imagen #{i} fuera de rango"));
        }

        let icon_id = (i + 1) as u16;
        push_res_entry(
            &mut res,
            RT_ICON,
            icon_id,
            0x0030, // MOVEABLE | PURE
            0x0409, // en-US
            &ico[img_off..img_end],
        );

        // GRPICONDIRENTRY: first 12 bytes of ICONDIRENTRY + 2-byte RT_ICON resource ID
        group_icon.extend_from_slice(&entry[0..12]);
        group_icon.extend_from_slice(&icon_id.to_le_bytes());
    }

    push_res_entry(
        &mut res,
        RT_GROUP_ICON,
        1,
        0x0030,
        0x0409,
        &group_icon,
    );

    Ok(res)
}

fn push_res_entry(
    out: &mut Vec<u8>,
    res_type: u16,
    res_id: u16,
    mem_flags: u16,
    lang_id: u16,
    data: &[u8],
) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize (ordinal TYPE + ordinal NAME)
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&mem_flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&lang_id.to_le_bytes()); // LanguageId
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);

    // Pad payload to 4-byte boundary
    let rem = data.len() % 4;
    if rem != 0 {
        out.resize(out.len() + (4 - rem), 0);
    }
}
