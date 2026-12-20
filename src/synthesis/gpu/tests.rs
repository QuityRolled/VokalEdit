use super::*;
    use crate::synthesis::inference::affine::Affine;

    fn pseudo(seed: usize, len: usize, scale: f32) -> Vec<f32> {
        (0..len)
            .map(|index| {
                let value = ((index * 37 + seed * 101) % 211) as f32 / 211.0 - 0.5;
                value * scale
            })
            .collect()
    }

    fn cpu_affine(values: &[f32], rows: usize, cols: usize, bias: Option<&[f32]>, input: &[f32], frames: usize) -> Vec<f32> {
        let mut output = vec![0.0f32; frames * rows];
        for frame in 0..frames {
            for row in 0..rows {
                let mut sum = 0.0f32;
                for k in 0..cols {
                    sum += input[frame * cols + k] * values[row * cols + k];
                }
                if let Some(bias) = bias {
                    sum += bias[row];
                }
                output[frame * rows + row] = sum;
            }
        }
        output
    }

    fn max_diff(left: &[f32], right: &[f32]) -> f32 {
        left.iter()
            .zip(right)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn offload_threshold_skips_tiny_layers() {
        assert!(!should_offload(1, 192, 192));
        assert!(!should_offload(0, 1024, 1024));
        assert!(should_offload(32, 64, 128));
        assert!(should_offload(16, 768, 768));
    }

    #[test]
    fn gpu_affine_matches_cpu_reference() {
        let frames = 32usize;
        let rows = 64usize;
        let cols = 128usize;
        let weights = pseudo(1, rows * cols, 0.25);
        let bias = pseudo(2, rows, 1.0);
        let input = pseudo(3, frames * cols, 1.0);
        let matrix = DenseMatrix::from_float(rows, cols, Arc::from(weights.clone())).unwrap();
        let cpu = cpu_affine(&weights, rows, cols, Some(&bias), &input, frames);
        let mut gpu = vec![0.0f32; frames * rows];
        match try_affine(&matrix, Some(&bias), &input, &mut gpu, frames).unwrap() {
            true => {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 1e-4, "GPU affine differs from CPU reference by {diff}");
            }
            false => eprintln!("gpu_affine_matches_cpu_reference: no GPU adapter, skipped"),
        }
    }

    #[test]
    fn gpu_convolution_matches_cpu_reference() {
        // packed layout: out_channels x in_channels per tap, blocked by 8 outputs
        let kernel = 3usize;
        let stride = 1usize;
        let dilation = 2usize;
        let padding = 1usize;
        let in_channels = 32usize;
        let out_channels = 32usize;
        let frames_in = 16usize;
        let taps: Vec<Vec<f32>> = (0..kernel)
            .map(|tap| pseudo(10 + tap, out_channels * in_channels, 0.2))
            .collect();
        let bias = pseudo(20, out_channels, 0.5);
        let input = pseudo(21, frames_in * in_channels, 1.0);
        let mut padded = vec![0.0f32; padding * in_channels];
        padded.extend_from_slice(&input);
        let receptive = (kernel - 1) * dilation + 1;
        let available = (padding + frames_in + padding) as isize;
        let out_frames = if available >= receptive as isize {
            ((available - receptive as isize) as usize) / stride + 1
        } else {
            0
        };
        // packed weights
        let block_length = kernel * in_channels * 8;
        let mut packed = vec![0.0f32; out_channels.div_ceil(8) * block_length];
        for block in 0..out_channels.div_ceil(8) {
            let first = block * 8;
            let width = (out_channels - first).min(8);
            for (tap, values) in taps.iter().enumerate() {
                for lane in 0..width {
                    for ic in 0..in_channels {
                        packed[block * block_length + tap * in_channels * 8 + ic * 8 + lane] =
                            values[(first + lane) * in_channels + ic];
                    }
                }
            }
        }
        let pending_frames = padded.len() / in_channels;
        let mut cpu = vec![0.0f32; out_frames * out_channels];
        for frame in 0..out_frames {
            for oc in 0..out_channels {
                let mut sum = bias[oc];
                for (tap, values) in taps.iter().enumerate() {
                    let src = frame * stride + tap * dilation;
                    if src >= pending_frames {
                        continue;
                    }
                    for ic in 0..in_channels {
                        sum += padded[src * in_channels + ic] * values[oc * in_channels + ic];
                    }
                }
                cpu[frame * out_channels + oc] = sum;
            }
        }
        let mut gpu = vec![0.0f32; out_frames * out_channels];
        match try_convolution(
            Arc::from(packed),
            block_length,
            in_channels,
            out_channels,
            kernel,
            stride,
            dilation,
            Some(&bias),
            &padded,
            pending_frames,
            out_frames,
            &mut gpu,
        )
        .unwrap()
        {
            true => {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 1e-4, "GPU convolution differs from CPU reference by {diff}");
            }
            false => eprintln!("gpu_convolution_matches_cpu_reference: no GPU adapter, skipped"),
        }
    }

    #[test]
    fn gpu_transposed_convolution_matches_cpu_reference() {
        let kernel = 3usize;
        let stride = 2usize;
        let dilation = 1usize;
        let in_channels = 32usize;
        let out_channels = 32usize;
        let frames = 24usize;
        let taps: Vec<Vec<f32>> = (0..kernel)
            .map(|tap| pseudo(30 + tap, out_channels * in_channels, 0.2))
            .collect();
        let bias = pseudo(40, out_channels, 0.5);
        let input = pseudo(41, frames * in_channels, 1.0);
        let block_length = kernel * in_channels * 8;
        let mut packed = vec![0.0f32; out_channels.div_ceil(8) * block_length];
        for block in 0..out_channels.div_ceil(8) {
            let first = block * 8;
            let width = (out_channels - first).min(8);
            for (tap, values) in taps.iter().enumerate() {
                for lane in 0..width {
                    for ic in 0..in_channels {
                        packed[block * block_length + tap * in_channels * 8 + ic * 8 + lane] =
                            values[(first + lane) * in_channels + ic];
                    }
                }
            }
        }
        // single final chunk without cropping: emitted frames 0..extent
        let extent = (frames - 1) * stride + (kernel - 1) * dilation + 1;
        let start_frame = 0usize;
        let out_frames = extent;
        let mut cpu = vec![0.0f32; out_frames * out_channels];
        for frame in 0..out_frames {
            for oc in 0..out_channels {
                let mut sum = bias[oc];
                for (tap, values) in taps.iter().enumerate() {
                    let delta = tap * dilation;
                    if frame < delta {
                        continue;
                    }
                    let numerator = frame - delta;
                    if numerator % stride != 0 {
                        continue;
                    }
                    let src = numerator / stride;
                    if src >= frames {
                        continue;
                    }
                    for ic in 0..in_channels {
                        sum += input[src * in_channels + ic] * values[oc * in_channels + ic];
                    }
                }
                cpu[frame * out_channels + oc] = sum;
            }
        }
        let mut gpu = vec![0.0f32; out_frames * out_channels];
        match try_transposed_convolution(
            Arc::from(packed),
            block_length,
            in_channels,
            out_channels,
            kernel,
            stride,
            dilation,
            Some(&bias),
            &input,
            frames,
            start_frame,
            out_frames,
            &mut gpu,
        )
        .unwrap()
        {
            true => {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 1e-4, "GPU transposed convolution differs from CPU reference by {diff}");
            }
            false => eprintln!("gpu_transposed_convolution_matches_cpu_reference: no GPU adapter, skipped"),
        }
    }

    #[test]
    fn gpu_gru_matches_cpu_reference() {
        let in_channels = 32usize;
        let hidden = 32usize;
        let frames = 24usize;
        let mut input_weights = Vec::new();
        let mut layers = Vec::new();
        for index in 0..3 {
            let values = pseudo(50 + index * 2, hidden * in_channels, 0.25);
            let bias = pseudo(60 + index * 2, hidden, 0.2);
            let matrix = DenseMatrix::from_float(hidden, in_channels, Arc::from(values.clone())).unwrap();
            layers.push(Affine::new(matrix, Some(Arc::from(bias.clone()))).unwrap());
            input_weights.push((values, bias));
        }
        let mut hidden_weights = Vec::new();
        for index in 0..3 {
            let values = pseudo(70 + index * 2, hidden * hidden, 0.25);
            let matrix = DenseMatrix::from_float(hidden, hidden, Arc::from(values.clone())).unwrap();
            let bias: Arc<[f32]> = Arc::from(pseudo(80 + index * 2, hidden, 0.2));
            layers.push(Affine::new(matrix, Some(bias.clone())).unwrap());
            hidden_weights.push((values, bias));
        }
        // CPU reference (matches engine reference math: reset/update biases merged)
        let input = pseudo(90, frames * in_channels, 1.0);
        let mut state = vec![0.0f32; hidden];
        let mut cpu = vec![0.0f32; frames * hidden];
        let bias_of = |index: usize| layers[index].bias().unwrap();
        for frame in 0..frames {
            let x = &input[frame * in_channels..(frame + 1) * in_channels];
            let mut reset = vec![0.0f32; hidden];
            let mut update = vec![0.0f32; hidden];
            let mut candidate = vec![0.0f32; hidden];
            for j in 0..hidden {
                let mut r = 0.0;
                let mut u = 0.0;
                let mut c = 0.0;
                for ic in 0..in_channels {
                    r += input_weights[0].0[j * in_channels + ic] * x[ic];
                    u += input_weights[1].0[j * in_channels + ic] * x[ic];
                    c += input_weights[2].0[j * in_channels + ic] * x[ic];
                }
                let mut hr = 0.0;
                let mut hu = 0.0;
                let mut hc = 0.0;
                for k in 0..hidden {
                    hr += hidden_weights[0].0[j * hidden + k] * state[k];
                    hu += hidden_weights[1].0[j * hidden + k] * state[k];
                    hc += hidden_weights[2].0[j * hidden + k] * state[k];
                }
                let r_total = r + bias_of(0)[j] + hr;
                let u_total = u + bias_of(1)[j] + hu;
                reset[j] = 1.0 / (1.0 + (-r_total).exp());
                update[j] = 1.0 / (1.0 + (-u_total).exp());
                c = (hc + bias_of(5)[j]) * reset[j] + c + bias_of(2)[j];
                candidate[j] = c.tanh();
            }
            for j in 0..hidden {
                state[j] = state[j] * update[j] + candidate[j] * (1.0 - update[j]);
                cpu[frame * hidden + j] = state[j];
            }
        }
        let mut gpu_hidden = vec![0.0f32; hidden];
        let mut gpu = vec![0.0f32; frames * hidden];
        let layers_array: [Affine; 6] = match layers.try_into() {
            Ok(array) => array,
            Err(_) => unreachable!(),
        };
        match try_gru(&layers_array, &input, &mut gpu, frames, &mut gpu_hidden, false).unwrap() {
            true => {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 5e-3, "GPU GRU differs from CPU reference by {diff}");
                for (a, b) in state.iter().zip(&gpu_hidden) {
                    assert!((a - b).abs() < 5e-3, "GPU GRU hidden state differs");
                }
            }
            false => eprintln!("gpu_gru_matches_cpu_reference: no GPU adapter, skipped"),
        }
    }

    fn cpu_unary(mode: u32, slope: f32, input: &[f32]) -> Vec<f32> {
        input
            .iter()
            .map(|&x| match mode {
                0 => x,
                1 => {
                    if x > 0.0 {
                        x
                    } else {
                        0.0
                    }
                }
                2 => 1.0 / (1.0 + (-x).exp()),
                3 => x / (1.0 + (-x).exp()),
                4 => x.tanh(),
                _ => {
                    if x > 0.0 {
                        x
                    } else {
                        slope * x
                    }
                }
            })
            .collect()
    }

    #[test]
    fn gpu_unary_activations_match_cpu_reference() {
        let input = pseudo(101, 32 * 160, 4.0);
        for (mode, slope) in [(1u32, 0.0f32), (2, 0.0), (3, 0.0), (4, 0.0), (5, 0.2)] {
            let cpu = cpu_unary(mode, slope, &input);
            let mut gpu = vec![0.0f32; input.len()];
            if try_unary(mode, slope, &input, &mut gpu) {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 1e-4, "GPU unary mode {mode} differs from CPU by {diff}");
            } else {
                eprintln!("gpu_unary_activations_matches_cpu_reference: no GPU adapter, skipped");
                return;
            }
        }
    }

    #[test]
    fn gpu_embedding_matches_cpu_reference() {
        let entries = 64usize;
        let features = 128usize;
        let weights: Arc<[f32]> = Arc::from(pseudo(102, entries * features, 1.0));
        let indices: Vec<f32> = (0..40).map(|i| ((i * 7 + 3) % entries) as f32).collect();
        let mut cpu = vec![0.0f32; indices.len() * features];
        for (row, &index) in indices.iter().enumerate() {
            let entry = index.round().clamp(0.0, (entries - 1) as f32) as usize;
            cpu[row * features..(row + 1) * features]
                .copy_from_slice(&weights[entry * features..(entry + 1) * features]);
        }
        let mut gpu = vec![0.0f32; cpu.len()];
        if try_embedding(features, entries, &weights, &indices, &mut gpu) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU embedding differs from CPU by {diff}");
        } else {
            eprintln!("gpu_embedding_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_layer_norm_matches_cpu_reference() {
        let frames = 32usize;
        let channels = 128usize;
        let epsilon = 1e-5f32;
        let input = pseudo(103, frames * channels, 2.0);
        let gain: Arc<[f32]> = Arc::from(pseudo(104, channels, 2.0));
        let bias: Arc<[f32]> = Arc::from(pseudo(105, channels, 0.5));
        let mut cpu = vec![0.0f32; input.len()];
        for (frame, (row, out)) in input
            .chunks_exact(channels)
            .zip(cpu.chunks_exact_mut(channels))
            .enumerate()
        {
            let sum: f32 = row.iter().sum();
            let mean = sum / channels as f32;
            let squares: f32 = row.iter().map(|v| v * v).sum();
            let std = (squares / channels as f32 + epsilon - mean * mean).sqrt();
            for c in 0..channels {
                out[c] = (row[c] - mean) / std * gain[c] + bias[c];
            }
            let _ = frame;
        }
        let mut gpu = vec![0.0f32; input.len()];
        if try_norm(0, channels, epsilon, Some(&gain), Some(&bias), &input, &mut gpu, frames) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU layer norm differs from CPU by {diff}");
        } else {
            eprintln!("gpu_layer_norm_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_rms_norm_matches_cpu_reference() {
        let frames = 32usize;
        let channels = 128usize;
        let epsilon = 1e-6f32;
        let input = pseudo(106, frames * channels, 2.0);
        let gain: Arc<[f32]> = Arc::from(pseudo(107, channels, 2.0));
        let mut cpu = vec![0.0f32; input.len()];
        for (row, out) in input
            .chunks_exact(channels)
            .zip(cpu.chunks_exact_mut(channels))
        {
            let squares: f32 = row.iter().map(|v| v * v).sum();
            let denom = (squares / channels as f32 + epsilon).sqrt();
            let scale = 1.0 / denom;
            for c in 0..channels {
                out[c] = (row[c] * scale) * gain[c];
            }
        }
        let mut gpu = vec![0.0f32; input.len()];
        if try_norm(1, channels, epsilon, Some(&gain), None, &input, &mut gpu, frames) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU RMS norm differs from CPU by {diff}");
        } else {
            eprintln!("gpu_rms_norm_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_channel_affine_matches_cpu_reference() {
        let frames = 32usize;
        let channels = 128usize;
        let input = pseudo(108, frames * channels, 2.0);
        let gain: Arc<[f32]> = Arc::from(pseudo(109, channels, 2.0));
        let bias: Arc<[f32]> = Arc::from(pseudo(110, channels, 0.5));
        let mut cpu = vec![0.0f32; input.len()];
        for (row, out) in input
            .chunks_exact(channels)
            .zip(cpu.chunks_exact_mut(channels))
        {
            for c in 0..channels {
                out[c] = row[c] * gain[c] + bias[c];
            }
        }
        let mut gpu = vec![0.0f32; input.len()];
        if try_channel_affine(&gain, &bias, &input, &mut gpu, frames) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU channel affine differs from CPU by {diff}");
        } else {
            eprintln!("gpu_channel_affine_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_softmax_matches_cpu_reference() {
        let rows = 32usize;
        let cols = 24usize;
        let input = pseudo(111, rows * cols, 4.0);
        let mut cpu = input.clone();
        for row in cpu.chunks_exact_mut(cols) {
            let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let sum: f32 = row.iter().map(|v| (v - max).exp()).sum();
            for value in row.iter_mut() {
                *value = (*value - max).exp() / sum;
            }
        }
        let mut gpu = vec![0.0f32; input.len()];
        if try_softmax(rows, cols, &input, &mut gpu) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU softmax differs from CPU by {diff}");
        } else {
            eprintln!("gpu_softmax_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_pooling_matches_cpu_reference() {
        let channels = 128usize;
        let in_frames = 72usize;
        let kernel = 3usize;
        let stride = 2usize;
        let dilation = 1usize;
        let out_frames = 32usize;
        let input = pseudo(112, in_frames * channels, 2.0);
        let mut cpu = vec![0.0f32; out_frames * channels];
        for frame in 0..out_frames {
            for tap in 0..kernel {
                let offset = (frame * stride + tap * dilation) * channels;
                for c in 0..channels {
                    cpu[frame * channels + c] += input[offset + c];
                }
            }
            for value in &mut cpu[frame * channels..(frame + 1) * channels] {
                *value /= kernel as f32;
            }
        }
        let mut gpu = vec![0.0f32; out_frames * channels];
        if try_pooling(
            &input,
            in_frames,
            out_frames,
            channels,
            kernel,
            stride,
            dilation,
            &mut gpu,
        ) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU pooling differs from CPU by {diff}");
        } else {
            eprintln!("gpu_pooling_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    #[test]
    fn gpu_attention_matches_cpu_reference() {
        let query_frames = 32usize;
        let key_frames = 128usize;
        let heads = 4usize;
        let key_channels = 48usize;
        let value_channels = 32usize;
        let query = pseudo(113, query_frames * heads * key_channels, 1.0);
        let key = pseudo(114, key_frames * heads * key_channels, 1.0);
        let value = pseudo(115, key_frames * heads * value_channels, 1.0);
        let scale = 1.0 / (key_channels as f32).sqrt();
        let mut cpu = vec![0.0f32; query_frames * heads * value_channels];
        let q_width = heads * key_channels;
        let v_width = heads * value_channels;
        for q in 0..query_frames {
            for head in 0..heads {
                let mut scores = vec![0.0f32; key_frames];
                for (k, score) in scores.iter_mut().enumerate() {
                    let qs = q * q_width + head * key_channels;
                    let ks = k * q_width + head * key_channels;
                    let mut dot = 0.0f32;
                    for c in 0..key_channels {
                        dot += query[qs + c] * key[ks + c];
                    }
                    *score = dot * scale;
                }
                let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let sum: f32 = scores.iter().map(|v| (v - max).exp()).sum();
                for (k, &score) in scores.iter().enumerate() {
                    let weight = (score - max).exp() / sum;
                    let vs = k * v_width + head * value_channels;
                    let os = q * v_width + head * value_channels;
                    for c in 0..value_channels {
                        cpu[os + c] += weight * value[vs + c];
                    }
                }
            }
        }
        match try_attention(
            &query,
            &key,
            &value,
            heads,
            key_channels,
            value_channels,
            query_frames,
            key_frames,
        ) {
            Some(gpu) => {
                let diff = max_diff(&cpu, &gpu);
                assert!(diff < 1e-4, "GPU attention differs from CPU by {diff}");
            }
            None => eprintln!("gpu_attention_matches_cpu_reference: no GPU adapter, skipped"),
        }
    }

    #[test]
    fn gpu_chain_matches_cpu_reference() {
        let frames = 32usize;
        let input_channels = 160usize;
        let hidden = 128usize;
        let input = pseudo(120, frames * input_channels, 1.0);
        let w1 = DenseMatrix::from_float(
            hidden,
            input_channels,
            Arc::from(pseudo(121, hidden * input_channels, 0.15)),
        )
        .unwrap();
        let b1: Arc<[f32]> = Arc::from(pseudo(122, hidden, 0.2));
        let w2 = DenseMatrix::from_float(
            input_channels,
            hidden,
            Arc::from(pseudo(123, input_channels * hidden, 0.15)),
        )
        .unwrap();
        let b2: Arc<[f32]> = Arc::from(pseudo(124, input_channels, 0.2));
        let gain: Arc<[f32]> = Arc::from(pseudo(125, input_channels, 1.5));
        let bias: Arc<[f32]> = Arc::from(pseudo(126, input_channels, 0.1));
        // CPU reference: affine -> sigmoid -> affine -> channel affine
        let mid = cpu_affine(&w1.values_shared(), hidden, input_channels, Some(&b1), &input, frames);
        let mid: Vec<f32> = cpu_unary(2, 0.0, &mid);
        let mut cpu = cpu_affine(&w2.values_shared(), input_channels, hidden, Some(&b2), &mid, frames);
        for (c, value) in cpu.iter_mut().enumerate() {
            let channel = c % input_channels;
            *value = *value * gain[channel] + bias[channel];
        }
        let ops = [
            ChainOp::Affine { matrix: &w1, bias: Some(&b1) },
            ChainOp::Unary { mode: 2, slope: 0.0 },
            ChainOp::Affine { matrix: &w2, bias: Some(&b2) },
            ChainOp::ChannelAffine { gain: &gain, bias: &bias },
        ];
        let mut gpu = vec![0.0f32; cpu.len()];
        if try_chain(&ops, &input, frames, input_channels, &mut gpu) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-4, "GPU chain differs from CPU by {diff}");
        } else {
            eprintln!("gpu_chain_matches_cpu_reference: no GPU adapter, skipped");
        }
    }

    fn assert_grid_fits(grid: (u32, u32, u32), limit: u32, total: u64) {
        assert!(grid.0 >= 1 && grid.1 >= 1 && grid.2 >= 1, "zero grid dimension: {grid:?}");
        assert!(
            grid.0 <= limit && grid.1 <= limit && grid.2 <= limit,
            "grid {grid:?} exceeds adapter limit {limit}"
        );
        let count = u64::from(grid.0) * u64::from(grid.1) * u64::from(grid.2);
        assert!(count >= total, "grid {grid:?} covers only {count} of {total} workgroups");
    }

    #[test]
    fn long_note_dispatch_grid_and_output_match_cpu_reference() {
        let limit = 65_535u32;
        let workgroups = 66_634u64;
        let items = workgroups as usize * KERNEL_WORKGROUP as usize;
        let grid = bounded_grid(workgroups, limit).expect("long note grid");
        assert_grid_fits(grid, limit, workgroups);
        assert!(grid.1 > 1 || grid.2 > 1, "long note must not use a single oversized axis");

        // Simulate the shader's flattened linear invocation mapping.
        let mut seen = vec![0u8; workgroups as usize];
        for z in 0..grid.2 {
            for y in 0..grid.1 {
                for x in 0..grid.0 {
                    let wg = u64::from(x)
                        + u64::from(grid.0) * (u64::from(y) + u64::from(grid.1) * u64::from(z));
                    if wg < workgroups {
                        seen[wg as usize] += 1;
                    }
                }
            }
        }
        assert!(seen.iter().all(|&count| count == 1), "flattened grid did not cover each workgroup once");

        let input: Vec<f32> = (0..items)
            .map(|index| (index % 211) as f32 / 211.0 - 0.5)
            .collect();
        let cpu: Vec<f32> = input.iter().map(|&x| if x > 0.0 { x } else { 0.0 }).collect();
        let mut simulated = vec![0.0f32; items];
        for z in 0..grid.2 {
            for y in 0..grid.1 {
                for x in 0..grid.0 {
                    let wg = u64::from(x)
                        + u64::from(grid.0) * (u64::from(y) + u64::from(grid.1) * u64::from(z));
                    if wg >= workgroups {
                        continue;
                    }
                    for lane in 0..u64::from(KERNEL_WORKGROUP) {
                        let index = (wg * u64::from(KERNEL_WORKGROUP) + lane) as usize;
                        if index < items {
                            let value = input[index];
                            simulated[index] = if value > 0.0 { value } else { 0.0 };
                        }
                    }
                }
            }
        }
        assert_eq!(simulated, cpu, "flattened long-note output differs from CPU reference");

        let mut gpu = vec![0.0f32; items];
        if try_unary(1, 0.0, &input, &mut gpu) {
            let diff = max_diff(&cpu, &gpu);
            assert!(diff < 1e-6, "long GPU activation differs from CPU reference by {diff}");
        } else {
            eprintln!("long_note_dispatch_grid_and_output_match_cpu_reference: no GPU adapter, simulated grid verified");
        }
    }

    #[test]
    fn every_kernel_plan_stays_within_adapter_workgroup_limits() {
        let limit = 65_535u32;

        // Activation, embedding, normalization, channel affine, softmax, attention and pooling
        // all share the flattened linear grid.
        for items in [
            66_634usize * KERNEL_WORKGROUP as usize,
            66_634usize * KERNEL_WORKGROUP as usize + 7,
        ] {
            let workgroups = (items as u64).div_ceil(u64::from(KERNEL_WORKGROUP));
            let grid = bounded_grid(workgroups, limit).unwrap();
            assert_grid_fits(grid, limit, workgroups);
        }

        // GEMM (fast and basic), including the GRU input projection GEMM.
        for fast in [true, false] {
            let tile = if fast { GEMM_TILE_FAST } else { GEMM_WORKGROUP } as u64;
            let frames = (65_536 * tile + 1) as usize;
            let rows = 32usize;
            let plan = gemm_dispatch_plan(frames, rows, fast, limit).unwrap();
            let total = (frames as u64).div_ceil(tile) * (rows as u64).div_ceil(tile);
            assert_grid_fits(plan.grid, limit, total);
            assert!(plan.tiles_x > limit, "test must exercise more than {limit} frame tiles");
        }
        let gru_frames = 65_536usize * GEMM_TILE_FAST as usize;
        let gru_plan = gemm_dispatch_plan(gru_frames, 3 * MAX_GRU_HIDDEN, true, limit).unwrap();
        let gru_total = (gru_frames as u64).div_ceil(u64::from(GEMM_TILE_FAST))
            * (3 * MAX_GRU_HIDDEN as u64).div_ceil(u64::from(GEMM_TILE_FAST));
        assert_grid_fits(gru_plan.grid, limit, gru_total);

        // Convolution (packed fast and basic) with both frame and channel tiles above the limit;
        // the single-workgroup GRU recurrence is always one workgroup.
        let out_frames = 65_536usize * 8 + 1;
        let out_channels = 65_536usize * 64 + 1;
        for fast in [true, false] {
            let plan = conv_dispatch_plan(out_frames, out_channels, fast, limit).unwrap();
            let frames = out_frames as u64;
            let channels = out_channels as u64;
            let total = if fast {
                channels.div_ceil(8).div_ceil(8) * frames.div_ceil(8)
            } else {
                frames.div_ceil(8) * channels.div_ceil(8)
            };
            assert_grid_fits(plan.grid, limit, total);
            assert!(plan.tiles_x > limit, "test must exercise more than {limit} conv tiles");
        }
        assert!(1 <= limit);

        // Tiny device limits exercise the 3D branch and the CPU-fallback refusal.
        let grid = bounded_grid(33, 4).unwrap();
        assert_grid_fits(grid, 4, 33);
        assert!(grid.2 > 1, "33 workgroups with limit 4 must use the third dimension");
        assert!(bounded_grid(65, 4).is_none(), "over-capacity dispatch must fall back to CPU");
    }
