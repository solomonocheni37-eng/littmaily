//! wgpu callback: render the desk shader offscreen, composite a textured quad into egui.
use eframe::egui_wgpu::{self, ScreenDescriptor};

pub struct DeskResources {
    scene_pipeline: wgpu::RenderPipeline,
    scene_bind: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
    quad_pipeline: wgpu::RenderPipeline,
    quad_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    quad_bind: Option<wgpu::BindGroup>,
    color_view: Option<wgpu::TextureView>,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    has_frame: bool,
}

impl DeskResources {
    pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("desk.uni"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("desk.bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let scene_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let scene_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("desk"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/desk.wgsl").into()),
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("desk.pipe"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let quad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
        });
        let quad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad.bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let quad_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&quad_bgl],
            push_constant_ranges: &[],
        });
        let quad_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad.pipe"),
            layout: Some(&quad_layout),
            vertex: wgpu::VertexState {
                module: &quad_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &quad_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            scene_pipeline,
            scene_bind,
            uniform_buf,
            quad_pipeline,
            quad_bgl,
            sampler,
            quad_bind: None,
            color_view: None,
            size: (0, 0),
            format: target,
            has_frame: false,
        }
    }

    fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("desk.color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let cv = tex.create_view(&Default::default());
        self.quad_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quad.bg"),
            layout: &self.quad_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&cv),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }));
        self.color_view = Some(cv);
        self.size = (w, h);
        self.has_frame = false;
    }
}

pub struct DeskCallback {
    pub time: f32,
    pub warmth: f32,
    pub frozen: bool,
    pub px_w: u32,
    pub px_h: u32,
}

impl egui_wgpu::CallbackTrait for DeskCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _sd: &ScreenDescriptor,
        _enc: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = res.get_mut::<DeskResources>() else {
            return vec![];
        };
        let w = self.px_w.clamp(16, 2048);
        let h = self.px_h.clamp(16, 2048);
        if r.size != (w, h) {
            r.resize(device, w, h);
        }

        let data = [
            self.time,
            self.warmth,
            0.0,
            0.0,
            w as f32,
            h as f32,
            0.0,
            0.0,
        ];
        queue.write_buffer(&r.uniform_buf, 0, bytemuck::cast_slice(&data));

        // Calm: composite the last frame. Render once if no frame exists yet.
        if self.frozen && r.has_frame {
            return vec![];
        }

        let Some(cv) = r.color_view.as_ref() else {
            return vec![];
        };
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("desk.enc"),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("desk.pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: cv,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&r.scene_pipeline);
            pass.set_bind_group(0, &r.scene_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        r.has_frame = true;
        vec![enc.finish()]
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        res: &egui_wgpu::CallbackResources,
    ) {
        let Some(r) = res.get::<DeskResources>() else {
            return;
        };
        let Some(qb) = r.quad_bind.as_ref() else {
            return;
        };
        let vp = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let sw = info.screen_size_px[0] as i32;
        let sh = info.screen_size_px[1] as i32;
        let x0 = vp.left_px.max(0);
        let y0 = vp.top_px.max(0);
        let x1 = (vp.left_px + vp.width_px as i32).min(sw);
        let y1 = (vp.top_px + vp.height_px as i32).min(sh);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let cx0 = clip.left_px.max(x0);
        let cy0 = clip.top_px.max(y0);
        let cx1 = (clip.left_px + clip.width_px as i32).min(x1);
        let cy1 = (clip.top_px + clip.height_px as i32).min(y1);
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }
        pass.set_viewport(
            x0 as f32,
            y0 as f32,
            (x1 - x0) as f32,
            (y1 - y0) as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(
            cx0 as u32,
            cy0 as u32,
            (cx1 - cx0) as u32,
            (cy1 - cy0) as u32,
        );
        pass.set_pipeline(&r.quad_pipeline);
        pass.set_bind_group(0, qb, &[]);
        pass.draw(0..4, 0..1);
    }
}
