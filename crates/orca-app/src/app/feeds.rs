use super::*;

impl OrcaApp {
    pub(super) fn spawn_news_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match tokio::time::timeout(
                Duration::from_secs(12),
                pia.get_news(Some(40), None, None, None, None),
            )
            .await
            {
                Ok(Ok(val)) => val,
                Ok(Err(err)) => serde_json::json!({ "error": err }),
                Err(_) => serde_json::json!({ "error": "News request timed out (12s)" }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::NewsLoaded(payload));
            }
        });
    }

    pub(super) fn spawn_social_posts_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match tokio::time::timeout(
                Duration::from_secs(12),
                pia.get_social_posts(),
            )
            .await
            {
                Ok(Ok(val)) => val,
                Ok(Err(err)) => serde_json::json!({ "error": err }),
                Err(_) => serde_json::json!({ "error": "X / Twitter feed fetch timed out" }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::SocialPostsLoaded(payload));
            }
        });
    }

    pub(super) fn spawn_calendar_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match pia.get_calendar().await {
                Ok(val) => val,
                Err(err) => serde_json::json!({ "error": err }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::CalendarLoaded(payload));
            }
        });
    }

    pub(super) fn spawn_macro_desk_fetches(&mut self, force: bool) {
        self.macro_desk
            .hydrate_from_db(self.core.db(), &self.symbols);
        if self.auth.is_none() || self.offline_preview || cfg!(test) || self.core.is_cancelled() {
            return;
        }
        let reqs = self.macro_desk.missing_fetch_requests(&self.symbols, force);
        for (sym, tf) in reqs {
            self.spawn_candles_fetch_for(sym, tf);
        }
    }

    pub(super) fn poll_f1_feeds(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let now = Instant::now();
        let due = self
            .monitor
            .poll_timers
            .due_feeds(now, self.active_view, self.ws_connected);
        if !due.any() {
            return;
        }
        self.monitor.poll_timers.mark_dispatched(&due, now);

        if due.prices {
            self.enqueue_daily_change_targets();
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(payload) = pia.get_prices().await {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::PricesLoaded(payload));
                    }
                }
            });
        }

        if due.orderbook {
            let symbol = self.active_symbol.clone();
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match pia.get_orderbook(&symbol).await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::OrderbookLoaded { symbol, payload });
                }
            });
        }

        if due.news {
            self.monitor.news_syncing = true;
            self.spawn_news_fetch();
        }

        if due.social {
            self.monitor.social_syncing = true;
            self.spawn_social_posts_fetch();
        }

        if due.calendar {
            self.spawn_calendar_fetch();
        }

        if due.us_liquidity {
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match orca_core::us_liquidity::get_us_liquidity().await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::UsLiquidityLoaded(payload));
                }
            });
        }

        if due.fear_greed {
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match orca_core::sentiment::get_market_fear_greed().await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::FearGreedLoaded(payload));
                }
            });
        }

        if due.treasury {
            let treasury = Arc::clone(self.core.treasury());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(quote) = treasury.get().await {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::TreasuryLoaded(quote));
                    }
                }
            });
        }
    }

    pub(super) fn spawn_maritime_fetch(&mut self) {
        if self.global_map.maritime_syncing || self.core.is_cancelled() {
            return;
        }
        self.global_map.maritime_syncing = true;
        self.global_map.last_maritime_poll = Some(Instant::now());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = orca_core::maritime::maritime_preview_snapshot().await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::MaritimeLoaded(res));
            }
        });
    }

    pub(super) fn spawn_flights_fetch(&mut self) {
        if self.global_map.flights_syncing || self.core.is_cancelled() {
            return;
        }
        self.global_map.flights_syncing = true;
        self.global_map.last_flights_poll = Some(Instant::now());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = orca_core::flights::get_flights_snapshot().await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::FlightsLoaded(res));
            }
        });
    }

    pub(super) fn spawn_footprint_fetch(&mut self) {
        if self.alpha_footprint_fetching || self.core.is_cancelled() {
            return;
        }
        let Some(fp_symbol) = resolve_footprint_symbol(&self.active_symbol) else {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_status = Some(format!(
                "Footprint preview supports BTC / ETH / SOL feeds (active: {})",
                self.active_symbol
            ));
            self.alpha_footprint_last_poll = Some(Instant::now());
            return;
        };
        let resolution =
            crate::charts::footprint::normalize_footprint_resolution(&self.active_tf).to_string();
        self.alpha_footprint_fetching = true;
        self.alpha_footprint_last_poll = Some(Instant::now());
        if self.alpha_footprint_snapshot.is_none() {
            self.alpha_footprint_status =
                Some(format!("Loading Footprint {fp_symbol} ({resolution})…"));
        }

        let symbol_req = fp_symbol.to_string();
        let res_req = resolution.clone();
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload =
                match orca_core::footprint::footprint_preview_snapshot(Some(symbol_req.clone()), res_req.clone()).await {
                    Ok(v) => v,
                    Err(err) => serde_json::json!({ "error": err }),
                };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::FootprintLoaded {
                    symbol: symbol_req,
                    resolution: res_req,
                    payload,
                });
            }
        });
    }

    pub(super) fn poll_alpha_footprint(&mut self) {
        if self.active_view != ViewId::Alpha
            || !self.alpha_footprint_active
            || self.offline_preview
            || self.core.is_cancelled()
            || self.alpha_footprint_fetching
        {
            return;
        }
        let due = self
            .alpha_footprint_last_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        if due {
            self.spawn_footprint_fetch();
        }
    }

    pub(super) fn poll_global_map_feeds(&mut self) {
        if self.active_view != ViewId::GlobalMap
            || self.offline_preview
            || self.core.is_cancelled()
        {
            return;
        }
        let flights_due = self
            .global_map
            .last_flights_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(12));
        if flights_due && !self.global_map.flights_syncing {
            self.spawn_flights_fetch();
        }
        if self.auth.is_some() {
            let ais_due = self
                .global_map
                .last_maritime_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(6));
            if ais_due && !self.global_map.maritime_syncing {
                self.spawn_maritime_fetch();
            }
        } else {
            self.global_map.ais_status = AisFeedStatus::Disabled;
        }
    }


    pub(super) fn spawn_symbol_logo_fetches(&mut self, symbols: Vec<String>) {
        let app_data_dir = self.core.paths().app_data_dir().to_path_buf();
        let offline_preview = self.offline_preview;
        for symbol in symbols {
            let tx = self.monitor.symbol_logos.sender();
            let cancel = self.core.cancel_flag();
            let repaint = Arc::clone(&self.repaint);
            let data_dir = app_data_dir.clone();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let sym_local = symbol.clone();
                let dir_local = data_dir.clone();
                let local_outcome = tokio::task::spawn_blocking(move || {
                    crate::views::monitor::logos::load_local_logo_bytes(
                        &sym_local,
                        Some(&dir_local),
                    )
                    .map(|bytes| {
                        crate::views::monitor::logos::decode_circular_logo(
                            &bytes,
                            crate::views::monitor::logos::LOGO_DECODE_SIZE,
                        )
                    })
                })
                .await
                .ok()
                .flatten();

                let outcome = if let Some(res) = local_outcome {
                    res
                } else if offline_preview {
                    Err("Offline preview: no local logo".to_string())
                } else {
                    let mut final_res = Err("No logo found".to_string());
                    for url in crate::views::monitor::logos::cdn_logo_candidates(&symbol) {
                        if cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(bytes) = orca_core::news_reader::fetch_image_bytes(&url).await {
                            if cancel.load(Ordering::SeqCst) {
                                return;
                            }
                            let sym_save = symbol.clone();
                            let dir_save = data_dir.clone();
                            let decoded = tokio::task::spawn_blocking(move || {
                                let img = crate::views::monitor::logos::decode_circular_logo(
                                    &bytes,
                                    crate::views::monitor::logos::LOGO_DECODE_SIZE,
                                )?;
                                crate::views::monitor::logos::save_cached_logo_bytes(
                                    &sym_save,
                                    &dir_save,
                                    &bytes,
                                );
                                Ok::<_, String>(img)
                            })
                            .await;
                            if let Ok(Ok(img)) = decoded {
                                final_res = Ok(img);
                                break;
                            }
                        }
                    }
                    final_res
                };

                if !cancel.load(Ordering::SeqCst) {
                    let _ = tx.send((symbol, outcome));
                    repaint();
                }
            });
        }
    }


    pub(super) fn spawn_research_run(&mut self, symbols: Vec<String>) {
        if self.core.is_cancelled() || symbols.len() < 2 {
            return;
        }
        self.research_req_seq = self.research_req_seq.saturating_add(1);
        let request_key = format!("research-{}", self.research_req_seq);
        self.research_view.syncing = true;
        self.research_view.error = None;
        self.research_view.last_request_key = Some(request_key.clone());

        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = private_analytics::private_analytics_run("research".to_string(), symbols).await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::ResearchLoaded {
                    request_key,
                    result: res,
                });
            }
        });
    }


    pub(super) fn spawn_map_tile_fetches(&mut self) {
        if self.core.is_cancelled() {
            return;
        }
        let batch = self.global_map.tile_cache.drain_pending_requests(10);
        if batch.is_empty() {
            return;
        }
        let tiles_root = self.core.paths().app_data_dir().join("map-tiles");
        for key in batch {
            let cache_path = tiles_root.join(key.cache_rel_path());
            let tx = self.map_tile_tx.clone();
            let repaint = Arc::clone(&self.repaint);
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let cached = tokio::fs::read(&cache_path)
                    .await
                    .ok()
                    .filter(|b| !b.is_empty());
                let tile_bytes = match cached {
                    Some(b) => Some(b),
                    None => match orca_core::news_reader::fetch_image_bytes(&key.tile_url()).await {
                        Ok(bytes) => {
                            if let Some(parent) = cache_path.parent() {
                                let _ = tokio::fs::create_dir_all(parent).await;
                            }
                            let _ = tokio::fs::write(&cache_path, &bytes).await;
                            Some(bytes)
                        }
                        Err(_) => None,
                    },
                };
                let decoded = if let Some(bytes) = tile_bytes {
                    tokio::task::spawn_blocking(move || {
                        crate::views::monitor::thumbs::decode_fit_image(&bytes, 512, 512).ok()
                    })
                    .await
                    .ok()
                    .flatten()
                } else {
                    None
                };
                let _ = tx.send((key, decoded));
                repaint();
            });
        }
    }


    pub(super) fn spawn_detect_ip_locale(&mut self, force: bool) {
        if self.settings_state.detecting_ip && !force {
            return;
        }
        self.settings_state.detecting_ip = true;
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(loc) = orca_core::news_reader::news_detect_locale(Some(force)).await {
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::LocaleDetected(loc));
                }
            }
        });
    }

    pub(super) fn open_external_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            if let Err(err) = open::that(trimmed) {
                self.push_log("WARN", format!("Failed to open URL: {err}"));
            }
        } else {
            self.push_log("WARN", "Ignored non-HTTP URL");
        }
    }

    pub(super) fn spawn_image_fetches<F>(
        &self,
        urls: Vec<String>,
        tx: tokio::sync::mpsc::UnboundedSender<crate::views::monitor::thumbs::ThumbFetchOutcome>,
        decode_fn: F,
    ) where
        F: Fn(&[u8]) -> Result<egui::ColorImage, String> + Send + Sync + 'static,
    {
        let decode_fn = Arc::new(decode_fn);
        for url in urls {
            let tx = tx.clone();
            let cancel = self.core.cancel_flag();
            let repaint = Arc::clone(&self.repaint);
            let decode_fn = Arc::clone(&decode_fn);
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let outcome = match orca_core::news_reader::fetch_image_bytes(&url).await {
                    Ok(bytes) => {
                        if cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        match tokio::task::spawn_blocking(move || decode_fn(&bytes)).await {
                            Ok(res) => res,
                            Err(err) => Err(format!("Image decode task failed: {err}")),
                        }
                    }
                    Err(err) => Err(err),
                };
                if !cancel.load(Ordering::SeqCst) {
                    let _ = tx.send((url, outcome));
                    repaint();
                }
            });
        }
    }

    pub(super) fn spawn_news_thumbnail_fetches(&mut self, urls: Vec<String>) {
        let tx = self.monitor.news_thumbs.sender();
        self.spawn_image_fetches(urls, tx, |bytes| {
            crate::views::monitor::thumbs::decode_cover_thumbnail(
                bytes,
                crate::views::monitor::thumbs::THUMB_DECODE_W,
                crate::views::monitor::thumbs::THUMB_DECODE_H,
            )
        });
    }

    pub(super) fn spawn_social_media_fetches(&mut self, urls: Vec<String>) {
        let tx = self.monitor.social_media.sender();
        self.spawn_image_fetches(urls, tx, |bytes| {
            crate::views::monitor::thumbs::decode_fit_image(
                bytes,
                crate::views::monitor::thumbs::SOCIAL_MEDIA_MAX_W,
                crate::views::monitor::thumbs::SOCIAL_MEDIA_MAX_H,
            )
        });
    }

}
