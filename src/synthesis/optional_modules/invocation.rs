use wasmi::{Engine, Linker, Memory, Module, Store, TypedFunc};

const MAX_BYTES: usize = 16 * 1024 * 1024;

fn transfer(
    store: &mut Store<()>,
    memory: &Memory,
    allocate: &TypedFunc<i32, i32>,
    bytes: &[u8],
) -> Result<(i32, i32), String> {
    if bytes.len() > MAX_BYTES {
        return Err("Module input exceeds 16 MiB".into());
    }
    if bytes.is_empty() {
        return Ok((0, 0));
    }
    let length = bytes.len() as i32;
    let pointer = allocate
        .call(&mut *store, length)
        .map_err(|error| error.to_string())?;
    memory
        .write(&mut *store, pointer as u32 as usize, bytes)
        .map_err(|error| error.to_string())?;
    Ok((pointer, length))
}

pub(super) fn run(
    engine: &Engine,
    module: &Module,
    input: &[u8],
    model: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut store = Store::new(engine, ());
    let mut linker = Linker::<()>::new(engine);
    super::host_math::install(&mut linker)?;
    let instance = linker
        .instantiate_and_start(&mut store, module)
        .map_err(|error| error.to_string())?;
    let version = instance
        .get_typed_func::<(), i32>(&store, "rynthv_provider_version")
        .map_err(|error| error.to_string())?;
    if version
        .call(&mut store, ())
        .map_err(|error| error.to_string())?
        != 1
    {
        return Err("Unsupported module interface version".into());
    }
    let memory = instance
        .get_memory(&store, "memory")
        .ok_or("Module has no exported memory")?;
    let allocate = instance
        .get_typed_func::<i32, i32>(&store, "rynthv_alloc")
        .map_err(|error| error.to_string())?;
    let release = instance
        .get_typed_func::<(i32, i32), ()>(&store, "rynthv_free")
        .map_err(|error| error.to_string())?;
    let call = instance
        .get_typed_func::<(i32, i32, i32, i32), i64>(&store, "rynthv_call")
        .map_err(|error| error.to_string())?;
    let (input_pointer, input_length) = transfer(&mut store, &memory, &allocate, input)?;
    let (model_pointer, model_length) =
        transfer(&mut store, &memory, &allocate, model.unwrap_or_default())?;
    let packed = call
        .call(
            &mut store,
            (input_pointer, input_length, model_pointer, model_length),
        )
        .map_err(|error| error.to_string())? as u64;
    let output_pointer = packed as u32;
    let output_length = (packed >> 32) as u32;
    if output_length as usize > MAX_BYTES {
        return Err("Module response exceeds 16 MiB".into());
    }
    let mut output = vec![0u8; output_length as usize];
    memory
        .read(&store, output_pointer as usize, &mut output)
        .map_err(|error| error.to_string())?;
    for (pointer, length) in [
        (input_pointer, input_length),
        (model_pointer, model_length),
        (output_pointer as i32, output_length as i32),
    ] {
        if pointer != 0 {
            release
                .call(&mut store, (pointer, length))
                .map_err(|error| error.to_string())?;
        }
    }
    let envelope: serde_json::Value = serde_json::from_slice(&output)
        .map_err(|error| format!("Invalid module response: {error}"))?;
    if envelope.get("ok").and_then(|value| value.as_bool()) != Some(true) {
        return Err(envelope
            .get("error")
            .and_then(|value| value.as_str())
            .unwrap_or("Module did not return a successful response")
            .to_owned());
    }
    serde_json::to_vec(
        envelope
            .get("value")
            .ok_or("Module response is missing its value")?,
    )
    .map_err(|error| error.to_string())
}
