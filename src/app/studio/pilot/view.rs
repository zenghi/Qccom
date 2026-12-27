use super::*;

impl App {
    pub(in crate::app::studio) fn open_pilot(&mut self, from_draft: bool) {
        #[cfg(test)]
        let fixture = from_draft && self.studio.pilot.driver.is_some();
        #[cfg(not(test))]
        let fixture = false;
        if !cfg!(windows) && !fixture {
            self.studio.note = t("外部窗口控制仅在 Windows 可用").into();
            return;
        }
        let st = &self.studio;
        if st.in_flight.is_some() || st.agent.running() || st.patch.running() || st.job.is_some() || st.safety.preview.is_some() {
            self.studio.note = t("请先结束当前任务").into();
            return;
        }
        if st.inline || st.safety.source || st.safety.log || !st.safety.attached.is_empty() || st.input.len() > 4096 || (st.ask.has_quote() && !st.input.is_empty()) {
            self.studio.note = t("请先保存或清空带附件的草稿，再打开桌面任务。").into();
            return;
        }
        let goal = if from_draft { requested(&st.input).unwrap_or_default() } else { st.input.trim() }.to_owned();
        #[cfg(test)]
        let mock = fixture.then(|| std::mem::take(&mut self.studio.pilot));
        self.studio.pilot = Pilot {
            scope: Some(self.pilot_scope()),
            goal,
            available: if from_draft { vec![] } else { desktop::windows() },
            ..Pilot::default()
        };
        self.studio.pending = None;
        self.studio.note.clear();
        if from_draft {
            self.studio.pilot.auto = Some(chat::Chat {
                grant: self.studio.desktop_grant.take(),
                ..Default::default()
            });
            #[cfg(test)]
            if let Some(mock) = mock {
                let task = &mut self.studio.pilot;
                task.driver = mock.driver;
                let windows = mock.selected.into_iter().map(|t| (t, "notepad.exe".to_owned())).collect::<Vec<_>>();
                let goal = task.goal.clone();
                task.spawn("fixture", 4, move |_| Ok(run::Update::Found(target::resolve(&goal, &windows)?, mock.screens)));
                return;
            }
            self.studio.pilot.discover();
            self.ctx.request_repaint();
        } else {
            self.studio.tab = Tab::Pilot;
        }
    }

    pub(in crate::app::studio) fn pilot_ui(&mut self, ui: &mut egui::Ui) {
        self.guard_pilot();
        if self.studio.pilot.scope.is_none() {
            self.studio.tab = Tab::Ask;
            return;
        }
        let st = &mut self.studio;
        let task = &mut st.pilot;
        let profile = &st.profile;
        let extra = &st.safety.extra;
        let mut deliver = false;
        let mut reset = false;
        let mut stop = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::Frame::new().inner_margin(10).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("桌面任务")).strong().size(16.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if task.result.is_none() {
                        stop |= ui.button(RichText::new(t("停止任务")).color(WARN())).on_hover_text("Esc").clicked();
                    } else {
                        deliver = ui.button(t("返回对话")).clicked();
                    }
                });
            });
            if stop && task.result.is_none() {
                task.finish(t("已停止"));
            }
            task.poll(profile, extra);
            ui.separator();
            let stage = (task.result.is_some(), task.pending.is_some(), task.screens.is_empty(), task.job.is_some(), task.turns);
            egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("pilot-body", stage)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 7.;
                if let Some(result) = &task.result {
                    ui.label(RichText::new(result).strong().color(ACCENT()));
                    reset = ui.button(t("重新选择窗口")).clicked();
                } else if task.job.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(format!("{} / {MAX_STEPS}  ·  {}", task.turns, task.status));
                    });
                } else if task.pending.is_some() {
                    task.review(ui, profile);
                } else {
                    task.configure(ui, profile, extra);
                }
                if !task.history.is_empty() {
                    ui.separator();
                    for (idx, line) in task.history.iter().enumerate().rev() {
                        ui.label(format!("{:02}    {line}", idx + 1));
                    }
                }
            });
        });
        if task.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        if deliver {
            self.deliver_pilot();
        } else if reset {
            let mut task = std::mem::take(&mut self.studio.pilot);
            self.studio.pilot = Pilot {
                scope: task.scope.take(),
                goal: task.goal,
                available: desktop::windows(),
                ..Pilot::default()
            };
        }
    }

    pub(in crate::app::studio) fn deliver_pilot(&mut self) {
        let mut task = std::mem::take(&mut self.studio.pilot);
        let goal = if task.goal.trim().is_empty() { t("桌面任务") } else { &task.goal };
        let mut lines = vec![task.result.take().unwrap_or_default()];
        lines.extend(task.history);
        let receipt = lines.into_iter().map(|s| format!("• {}", printable(&s, 1024))).collect::<Vec<_>>().join("\n\n");
        let root = self.studio_root();
        self.studio.record_pilot(root, goal, receipt);
    }
}

impl Pilot {
    pub(super) fn review(&mut self, ui: &mut egui::Ui, p: &Profile) {
        let Some(step) = &self.pending else { return };
        ui.colored_label(WARN(), t("等待本次授权"));
        if let Some(target) = self.selected.get(step.window) {
            ui.label(format!("PID {}    {}", target.pid, printable(&target.title, 512)));
        }
        show_step(ui, step);
        self.image(ui);
        let approve = ui.button(t("确认执行一次")).clicked();
        if approve {
            let step = self.pending.take();
            self.dispatch(step, p.validate_address() == Ok(true));
        }
    }

    fn configure(&mut self, ui: &mut egui::Ui, p: &Profile, extra: &str) {
        let ready = !self.screens.is_empty();
        let edit = ui.add(
            egui::TextEdit::multiline(&mut self.goal)
                .char_limit(1024)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(t("例如，查看两个窗口中的版本号并比较差异")),
        );
        if edit.changed() {
            self.confirmed = false;
            self.permits.clear();
        }
        if !ready {
            ui.small(t("选 1–3 个已还原的窗口。识别在本机进行，不会自动发送。"));
            ui.horizontal(|ui| {
                if ui.small_button(t("刷新")).clicked() {
                    self.available = desktop::windows();
                    self.selected.clear();
                }
                ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(f32::INFINITY).hint_text(t("筛选窗口")));
            });
            let query = self.filter.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("pilot-targets")
                .max_height((ui.clip_rect().height() * 0.42).clamp(100., 330.))
                .show(ui, |ui| {
                    for target in &self.available {
                        let pos = self.selected.iter().position(|s| s == target);
                        if pos.is_none() && !target.title.to_lowercase().contains(&query) {
                            continue;
                        }
                        let name = printable(&target.title, 512);
                        let label = format!("{}  {name}", pos.map_or_else(|| "＋".to_owned(), |n| format!("#{}", n + 1)));
                        let row = ui
                            .add_enabled(pos.is_some() || self.selected.len() < MAX_WINDOWS, egui::Button::new(label).selected(pos.is_some()).truncate())
                            .on_hover_text(format!("{name}\nPID {}", target.pid));
                        if row.clicked() {
                            if let Some(i) = pos {
                                self.selected.remove(i);
                            } else {
                                self.selected.push(target.clone());
                            }
                        }
                    }
                });
            ui.checkbox(&mut self.picture, t("附带首个窗口的图像"));
            if self.picture {
                ui.small(t("图像无法自动脱敏，请先移开敏感内容。"));
            }
            if ui.add_enabled(!self.selected.is_empty(), egui::Button::new(t("识别控件"))).clicked() {
                self.preview();
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, target) in self.selected.iter().enumerate() {
                let n = format!("#{} · {}", i + 1, printable(&target.title, 18));
                if ui.selectable_label(self.active == i, n).on_hover_text(&target.title).clicked() {
                    self.active = i;
                    self.picked = None;
                    self.field.clear();
                    self.texture = None;
                }
            }
            if ui.small_button(t("重新选择窗口")).clicked() {
                self.clear_screens();
            }
        });
        if self.screens.is_empty() {
            return;
        }
        self.image(ui);
        if self.queue.is_empty() {
            let local = self.model_allowed(p);
            if !self.goal.trim().is_empty() {
                match local {
                    Err(e) => {
                        ui.small(e);
                    }
                    Ok(local) => {
                        ui.strong(format!("{} · {}", p.name, p.model));
                        ui.small(p.endpoint(false));
                        ui.small(t("模型将逐步读取任务、所选窗口标题、控件和操作记录。可自动聚焦和导航，未授权的点击及文字替换需核对。"));
                        if self.picture {
                            if local {
                                ui.colored_label(WARN(), t("本机模型可在每步查看当前目标的图像。"));
                            } else {
                                ui.colored_label(WARN(), t("仅首轮发送 #1 图像，后续仅发送控件信息。"));
                            }
                        }
                        let (masked, n) = guard::mask(&self.goal, &p.key, extra);
                        if n > 0 {
                            ui.label(masked);
                        }
                        for grant in &self.permits {
                            ui.small(format!("{} · {}", t("单次授权"), grant.caption()));
                        }
                        if !local {
                            ui.checkbox(&mut self.confirmed, t("本任务允许发送上述信息到此服务"));
                        }
                        if self.picture && self.active != 0 {
                            ui.weak(t("切回 #1 核对图像后再开始。"));
                        }
                        if ui
                            .add_enabled((!self.picture || self.active == 0) && (local || self.confirmed), egui::Button::new(t("开始 AI 桌面任务")))
                            .clicked()
                        {
                            self.active = 0;
                            self.manual = false;
                            self.advance(p, extra);
                            return;
                        }
                    }
                }
            }
        } else {
            egui::Frame::group(ui.style()).fill(BG2()).show(ui, |ui| {
                ui.strong(format!("{} · {}/{MAX_STEPS}", t("离线步骤"), self.queue.len()));
                let mut remove = None;
                for (i, step) in self.queue.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        if ui.small_button(format!("{} ×", i + 1)).clicked() {
                            remove = Some(i);
                        }
                        ui.vertical(|ui| show_step(ui, step));
                    });
                }
                if let Some(i) = remove {
                    self.queue.remove(i);
                }
                ui.small(t("按顺序执行一次，不调用模型。已执行的操作不会自动撤销。"));
                if !self.queue.is_empty() && ui.button(t("确认运行所列步骤")).clicked() {
                    self.manual = true;
                    self.advance(p, extra);
                }
            });
        }
        if self.job.is_some() {
            return;
        }
        ui.separator();
        self.controls(ui, p, extra);
    }

    fn controls(&mut self, ui: &mut egui::Ui, p: &Profile, extra: &str) {
        let Some(screen) = self.screens.get(self.active) else { return };
        ui.strong(format!("{} · {}", t("控件列表"), screen.controls.len()));
        ui.small(t("选中控件可编排跨窗口步骤，全程在本机运行。"));
        if screen.controls.is_empty() {
            ui.weak(t("未发现可访问的控件。可使用图像进行只读分析。"));
            return;
        }
        egui::ScrollArea::vertical().id_salt(("controls", self.active)).max_height(180.).show(ui, |ui| {
            for (i, c) in screen.controls.iter().enumerate() {
                let row = format!("{}  {}  {}", i + 1, c.role, printable(&c.name, 128));
                if ui.add(egui::Button::new(row).selected(self.picked == Some(i)).truncate()).on_hover_text(&c.name).clicked() {
                    self.picked = Some(i);
                    self.field.clear();
                }
            }
        });
        let Some(c) = self.picked.and_then(|i| screen.controls.get(i)) else { return };
        ui.label(format!("{} · {}", c.role, printable(&c.name, 160)));
        if !c.enabled || self.queue.len() >= MAX_STEPS {
            return;
        }
        let mut add = None;
        let grant = Step {
            window: self.active,
            control: c.clone(),
            input: Input::Click,
        };
        if self.queue.is_empty() && grant.permittable() {
            let mut allowed = self.permits.contains(&grant);
            if ui.checkbox(&mut allowed, t("本任务允许 AI 点击此控件一次")).changed() {
                if allowed {
                    self.permits.push(grant);
                } else {
                    self.permits.retain(|s| s != &grant);
                }
                self.confirmed = false;
            }
        }
        ui.horizontal_wrapped(|ui| {
            if c.clickable && ui.small_button(t("点击")).clicked() {
                add = Some(Input::Click);
            }
            if (c.writable || c.navigable) && ui.small_button(t("聚焦控件")).clicked() {
                add = Some(Input::Focus);
            }
            if c.navigable {
                ui.menu_button(t("按键"), |ui| {
                    for key in KEYS {
                        if ui.button(key).clicked() {
                            add = Some(Input::Key(key.into()));
                            ui.close_menu();
                        }
                    }
                });
            }
        });
        if c.writable {
            ui.add(
                egui::TextEdit::singleline(&mut self.field)
                    .char_limit(512)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("替换输入框全部内容")),
            );
            let ok = safe_text(&self.field, 512) && !self.field.trim().is_empty() && guard::mask(&self.field, &p.key, extra).1 == 0;
            if ui.add_enabled(ok, egui::Button::new(t("添加输入步骤"))).clicked() {
                add = Some(Input::Type(std::mem::take(&mut self.field)));
            }
        }
        if let Some(input) = add {
            self.permits.clear();
            self.queue.push_back(Step {
                window: self.active,
                control: c.clone(),
                input,
            });
            self.confirmed = false;
        }
    }

    pub(super) fn image(&mut self, ui: &mut egui::Ui) {
        let Some(screen) = self.screens.get(self.active) else { return };
        let Some(bytes) = screen.jpeg.as_ref() else { return };
        if self.texture.is_none() {
            let Ok(img) = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg) else {
                ui.weak(t("图像读取失败"));
                return;
            };
            let rgb = img.to_rgb8();
            self.texture = Some(ui.ctx().load_texture(
                "pilot-review",
                egui::ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], rgb.as_raw()),
                Default::default(),
            ));
        }
        if let Some(texture) = &self.texture {
            let size = texture.size_vec2();
            let scale = (ui.available_width() / size.x).min(350. / size.y).min(1.);
            let resp = ui.add(egui::Image::new(texture).fit_to_exact_size(size * scale).sense(egui::Sense::click()));
            let box_of = |rect: [i32; 4]| {
                let offset = |x: i32, y: i32| resp.rect.min + vec2(x as f32, y as f32) * scale;
                Rect::from_min_max(offset(rect[0], rect[1]), offset(rect[2], rect[3])).intersect(resp.rect)
            };
            if self.pending.is_none() {
                if let Some(point) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                    self.picked = screen
                        .controls
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| {
                            let rect = box_of(c.rect?);
                            rect.contains(point).then_some((i, rect.area()))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(i, _)| i);
                    self.field.clear();
                }
            }
            if let Some(rect) = self.picked.and_then(|i| screen.controls.get(i)).and_then(|c| c.rect) {
                ui.painter().rect_stroke(box_of(rect), 3., egui::Stroke::new(2.0_f32, ACCENT()), egui::StrokeKind::Inside);
            }
        }
    }
}

fn show_step(ui: &mut egui::Ui, step: &Step) {
    ui.label(step.caption());
    if let Input::Type(text) | Input::Fill(text) = &step.input {
        ui.add(egui::Label::new(RichText::new(text).monospace()).wrap());
    }
}
