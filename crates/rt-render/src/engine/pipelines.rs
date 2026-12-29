use super::*;

impl VulkanEngine {
    fn save_pipeline_cache(&self) {
        // Persist the pipeline cache back to disk atomically so subsequent launches
        // can skip recompiling compute, UI, and newly compiled visualizer pipelines.
        if let (Some(path), Some(cache)) = (&self.pipeline_cache_path, &self.pipeline_cache)
            && let Some(data) = cache.get_data()
        {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, &data).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    pub fn ensure_visualizer_pipeline(&mut self, i: usize) {
        if i >= self.render_pipelines.len() || self.render_pipelines[i].is_some() {
            return;
        }
        let vis_def = &crate::state::VISUALIZERS[i];
        let is_mesh_3d = matches!(
            vis_def.pipeline_type,
            crate::state::PipelineType::Mesh3D { .. }
        );
        let source = &self.shader_sources[i];
        let scope_main = self.device.push_error_scope(wgpu::ErrorFilter::Validation);

        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&format!("Shader {}", i)),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(source.as_str())),
            });

        let (layout, vertex_buffers, primitive, vs_entry) = if vis_def.id == 14 || vis_def.id == 13
        {
            (
                &self.racer_pipeline_layout,
                vec![Some(Vertex::desc())],
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main_3d",
            )
        } else if vis_def.id == 20 {
            (
                &self._biolum_render_pipeline_layout,
                vec![Some(Vertex::desc())],
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main_3d",
            )
        } else if vis_def.id == 23 {
            (
                &self.lyrics_render_pipeline_layout_3d,
                vec![Some(Vertex::desc())],
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main_3d",
            )
        } else if vis_def.id == 31 {
            (
                &self.neon_acoustic_render_pipeline_layout_3d,
                vec![Some(Vertex::desc())],
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main_3d",
            )
        } else if vis_def.id == 32 {
            (
                &self.flip_disc_render_pipeline_layout,
                Vec::new(),
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main",
            )
        } else if matches!(vis_def.id, 6 | 7 | 16 | 28 | 33) {
            (
                &self.fluid_score_render_pipeline_layout,
                Vec::new(),
                wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                "vs_main",
            )
        } else {
            match vis_def.pipeline_type {
                crate::state::PipelineType::FullscreenTriangle => (
                    &self.render_pipeline_layout,
                    Vec::new(),
                    wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        strip_index_format: None,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        polygon_mode: wgpu::PolygonMode::Fill,
                        unclipped_depth: false,
                        conservative: false,
                    },
                    "vs_main",
                ),
                crate::state::PipelineType::Mesh3D { .. } => (
                    &self.render_pipeline_layout_3d,
                    vec![Some(Vertex::desc())],
                    wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        strip_index_format: None,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        polygon_mode: wgpu::PolygonMode::Fill,
                        unclipped_depth: false,
                        conservative: false,
                    },
                    "vs_main_3d",
                ),
            }
        };

        let target_format = if vis_def.id == 14 || vis_def.id == 13 {
            wgpu::TextureFormat::Rgba16Float
        } else {
            self.config.format
        };
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("Render Pipeline {}", i)),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs_entry),
                    buffers: &vertex_buffers,
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(if vis_def.id == 4 || vis_def.id == 20 {
                            wgpu::BlendState {
                                color: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::One,
                                    operation: wgpu::BlendOperation::Add,
                                },
                                alpha: wgpu::BlendComponent::OVER,
                            }
                        } else if vis_def.id == 3 {
                            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
                        } else {
                            wgpu::BlendState::REPLACE
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive,
                depth_stencil: if is_mesh_3d {
                    Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(vis_def.id != 4 && vis_def.id != 20),
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    })
                } else {
                    None
                },
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: self.pipeline_cache.as_ref(),
            });

        let error_future = scope_main.pop();
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });

        if let Some(error) = pollster::block_on(error_future) {
            eprintln!("WGSL compilation error in visualizer {}: {:?}", i, error);
            self.render_pipelines[i] = Some(if is_mesh_3d {
                self.fallback_pipeline_3d.clone()
            } else {
                self.fallback_pipeline.clone()
            });
        } else {
            self.render_pipelines[i] = Some(pipeline);
            if vis_def.id == 14 {
                let scope_rival = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
                let rival_pipe =
                    self.device
                        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                            label: Some("Racer Rival Render Pipeline"),
                            layout: Some(&self.racer_pipeline_layout),
                            vertex: wgpu::VertexState {
                                module: &shader,
                                entry_point: Some("vs_main_rival"),
                                buffers: &[Some(Vertex::desc())],
                                compilation_options: wgpu::PipelineCompilationOptions::default(),
                            },
                            fragment: Some(wgpu::FragmentState {
                                module: &shader,
                                entry_point: Some("fs_main"),
                                targets: &[Some(wgpu::ColorTargetState {
                                    format: wgpu::TextureFormat::Rgba16Float,
                                    blend: Some(wgpu::BlendState::REPLACE),
                                    write_mask: wgpu::ColorWrites::ALL,
                                })],
                                compilation_options: wgpu::PipelineCompilationOptions::default(),
                            }),
                            primitive: wgpu::PrimitiveState {
                                topology: wgpu::PrimitiveTopology::TriangleList,
                                strip_index_format: None,
                                front_face: wgpu::FrontFace::Ccw,
                                cull_mode: None,
                                polygon_mode: wgpu::PolygonMode::Fill,
                                unclipped_depth: false,
                                conservative: false,
                            },
                            depth_stencil: Some(wgpu::DepthStencilState {
                                format: wgpu::TextureFormat::Depth32Float,
                                depth_write_enabled: Some(true),
                                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                                stencil: wgpu::StencilState::default(),
                                bias: wgpu::DepthBiasState::default(),
                            }),
                            multisample: wgpu::MultisampleState::default(),
                            multiview_mask: None,
                            cache: self.pipeline_cache.as_ref(),
                        });
                let rival_err = scope_rival.pop();
                let _ = self.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                });
                if let Some(error) = pollster::block_on(rival_err) {
                    eprintln!("Racer rival pipeline validation error: {:?}", error);
                    self.racer_rival_pipeline = None;
                } else {
                    self.racer_rival_pipeline = Some(rival_pipe);
                }
            } else if vis_def.id == 13 {
                let lp = self
                    .device
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("Lamp Render Pipeline"),
                        layout: Some(&self.racer_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some("vs_lamp"),
                            buffers: &[Some(Vertex::desc())],
                            compilation_options: wgpu::PipelineCompilationOptions::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some("fs_lamp"),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: wgpu::TextureFormat::Rgba16Float,
                                blend: Some(wgpu::BlendState::REPLACE),
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: wgpu::PipelineCompilationOptions::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            strip_index_format: None,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: None,
                            polygon_mode: wgpu::PolygonMode::Fill,
                            unclipped_depth: false,
                            conservative: false,
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(wgpu::CompareFunction::LessEqual),
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState {
                            count: 1,
                            mask: !0,
                            alpha_to_coverage_enabled: false,
                        },
                        multiview_mask: None,
                        cache: self.pipeline_cache.as_ref(),
                    });
                self.lamp_pipeline = lp;
            } else if vis_def.id == 20 {
                let scope_biolum = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
                let bg_pipe = self
                    .device
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("Biolum Sky/Horizon BG Pipeline"),
                        layout: Some(&self.render_pipeline_layout_3d),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some("vs_bg"),
                            buffers: &[],
                            compilation_options: wgpu::PipelineCompilationOptions::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some("fs_bg"),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: self.config.format,
                                blend: Some(wgpu::BlendState::REPLACE),
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: wgpu::PipelineCompilationOptions::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            strip_index_format: None,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: None,
                            polygon_mode: wgpu::PolygonMode::Fill,
                            unclipped_depth: false,
                            conservative: false,
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(wgpu::CompareFunction::Always),
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask: None,
                        cache: self.pipeline_cache.as_ref(),
                    });
                let ocean_pipe =
                    self.device
                        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                            label: Some("Biolum 3D Ocean Surface Pipeline"),
                            layout: Some(&self._biolum_render_pipeline_layout),
                            vertex: wgpu::VertexState {
                                module: &shader,
                                entry_point: Some("vs_ocean"),
                                buffers: &[Some(Vertex::desc())],
                                compilation_options: wgpu::PipelineCompilationOptions::default(),
                            },
                            fragment: Some(wgpu::FragmentState {
                                module: &shader,
                                entry_point: Some("fs_ocean"),
                                targets: &[Some(wgpu::ColorTargetState {
                                    format: self.config.format,
                                    blend: Some(wgpu::BlendState::REPLACE),
                                    write_mask: wgpu::ColorWrites::ALL,
                                })],
                                compilation_options: wgpu::PipelineCompilationOptions::default(),
                            }),
                            primitive: wgpu::PrimitiveState {
                                topology: wgpu::PrimitiveTopology::TriangleList,
                                strip_index_format: None,
                                front_face: wgpu::FrontFace::Ccw,
                                cull_mode: None,
                                polygon_mode: wgpu::PolygonMode::Fill,
                                unclipped_depth: false,
                                conservative: false,
                            },
                            depth_stencil: Some(wgpu::DepthStencilState {
                                format: wgpu::TextureFormat::Depth32Float,
                                depth_write_enabled: Some(true),
                                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                                stencil: wgpu::StencilState::default(),
                                bias: wgpu::DepthBiasState::default(),
                            }),
                            multisample: wgpu::MultisampleState::default(),
                            multiview_mask: None,
                            cache: self.pipeline_cache.as_ref(),
                        });
                let biolum_err = scope_biolum.pop();
                let _ = self.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                });
                if let Some(error) = pollster::block_on(biolum_err) {
                    eprintln!("Biolum auxiliary pipeline validation error: {:?}", error);
                    self.biolum_bg_pipeline = None;
                    self.biolum_ocean_pipeline = None;
                } else {
                    self.biolum_bg_pipeline = Some(bg_pipe);
                    self.biolum_ocean_pipeline = Some(ocean_pipe);
                }
            }
            self.save_pipeline_cache();
        }
    }
}
