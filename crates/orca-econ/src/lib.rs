pub mod analytics;
pub mod columnar;
pub mod error;
pub mod geospatial;
pub mod models;
pub mod protocol;
pub mod providers;

pub use error::EconError;
pub use models::*;
pub use protocol::{
    CompressionCodec, WireEnvelope, WireFormat, WsClientMessage, WsServerMessage, PROTOCOL_VERSION,
};
pub use providers::{ProviderDefinition, ProviderId};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn world_bank_parser_preserves_null_as_none_never_zero() {
        let sample = br#"[
            {"page":1,"pages":1,"per_page":10,"total":2},
            [
                {"indicator":{"id":"NY.GDP.MKTP.CD","value":"GDP"},"country":{"id":"US","value":"United States"},"countryiso3code":"USA","date":"2024","value":29184890000000},
                {"indicator":{"id":"NY.GDP.MKTP.CD","value":"GDP"},"country":{"id":"US","value":"United States"},"countryiso3code":"USA","date":"2025","value":null}
            ]
        ]"#;
        let meta = providers::world_bank_default_indicators()
            .into_iter()
            .find(|i| i.code == "NY.GDP.MKTP.CD")
            .unwrap();
        let obs = providers::parse_world_bank_v2_json(sample, "wb_macro_core", &meta, 1).unwrap();
        assert_eq!(obs.len(), 2);
        assert_eq!(obs[0].country_iso3, "USA");
        assert_eq!(obs[0].value, Some(29_184_890_000_000.0));
        assert_eq!(obs[0].quality, DataQualityFlag::Observed);
        assert_eq!(obs[1].value, None);
        assert_eq!(obs[1].quality, DataQualityFlag::Missing);
    }

    #[test]
    fn world_bank_parser_rejects_malformed_and_error_payloads() {
        let meta = providers::world_bank_default_indicators().remove(0);
        assert!(providers::parse_world_bank_v2_json(b"{not-json", "wb", &meta, 1).is_err());
        let err_payload = br#"[{"message":[{"id":"120","key":"Invalid value"}]}]"#;
        assert!(providers::parse_world_bank_v2_json(err_payload, "wb", &meta, 1).is_err());
    }

    #[test]
    fn eia_usgs_black_marble_food_infra_gleif_sec_parsers_work() {
        let eia = br#"{"response":{"data":[{"period":"2025-01","series":"WCRFPUS2","duoarea":"USA","units":"MBBL/D","value":"13200.5"}]}}"#;
        let (eobs, erec) =
            providers::parse_eia_v2_json(eia, "eia_energy", "production", 1).unwrap();
        assert_eq!(eobs.len(), 1);
        assert_eq!(erec[0].value, Some(13200.5));

        let usgs = b"country,year,commodity,production,reserves,unit\nIDN,2024,Nickel,2200000,55000000,metric_tons\nPHL,2024,Nickel,330000,4800000,metric_tons\n";
        let (_, mrec) = providers::parse_usgs_mcs_csv(usgs, "Nickel", 1).unwrap();
        assert_eq!(mrec.len(), 2);
        let hhi = analytics::hhi_concentration(
            &mrec.iter().filter_map(|r| r.production).collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(hhi > 7000.0 && hhi <= 10_000.0);

        let ntl = b"country_iso3,region,lat,lon,date,mean_radiance,yoy_change_pct\nIDN,Jakarta,-6.2,106.8,2025-01,42.5,3.1\n";
        let cells = providers::parse_wb_black_marble_csv(ntl).unwrap();
        assert_eq!(cells.len(), 1);
        assert!(cells[0].is_activity_proxy);
        assert_eq!(cells[0].quality, DataQualityFlag::Proxy);

        let food = b"date,adm1_name,mkt_name,commodity,price,currency,unit,lat,lon\n2025-02-01,Jawa Barat,Bandung,Rice,14500,IDR,kg,-6.91,107.61\n";
        let (_, frec) = providers::parse_wb_indonesia_food_csv(food, 1).unwrap();
        assert_eq!(frec[0].price, Some(14500.0));

        let infra = b"project_id,country_iso3,sector,subsector,project_name,financial_closure_year,investment_usd_millions,private_share_pct,sponsors\nP1,IDN,Energy,Solar,Java Solar,2024,250.5,80,PLN\n";
        let irec = providers::parse_wb_infrastructure_csv(infra).unwrap();
        assert_eq!(irec[0].investment_usd_millions, Some(250.5));

        let gleif = br#"{"data":[{"id":"5493001KJTIIGC8Y1R12","attributes":{"entity":{"legalName":{"name":"Example Corp"},"legalAddress":{"country":"US","city":"New York"}},"registration":{"status":"ISSUED"}},"relationships":{"direct-parent":{"data":{"id":"549300PARENT00000001"}}}}]}"#;
        let (ents, rels) = providers::parse_gleif_lei_json(gleif).unwrap();
        assert_eq!(ents.len(), 1);
        assert_eq!(rels.len(), 1);
        assert!(rels[0]
            .relationship_scope
            .contains("NOT complete beneficial ownership"));

        let sec = br#"{"facts":{"us-gaap":{"Revenues":{"units":{"USD":[{"form":"10-K","end":"2024-12-31","filed":"2025-02-10","val":100000000}]}}}}}"#;
        let sobs = providers::parse_sec_companyfacts_json(sec, "0000320193", "AAPL", 1).unwrap();
        assert_eq!(sobs.len(), 1);
        assert_eq!(
            sobs[0].publication_date,
            Some(NaiveDate::from_ymd_opt(2025, 2, 10).unwrap())
        );
    }

    #[test]
    fn envelope_roundtrip_skips_tiny_compression_and_blocks_zip_bomb() {
        let small = vec![1u8, 2, 3, 4];
        let env =
            protocol::encode_envelope(&small, WireFormat::Binary, 7, 1, 2, CompressionCodec::Gzip)
                .unwrap();
        assert_eq!(env.compression, CompressionCodec::None);
        let frame = protocol::encode_envelope_bytes(&env).unwrap();
        let env_back = protocol::decode_envelope_bytes(&frame).unwrap();
        let decoded: Vec<u8> = protocol::decode_envelope(&env_back).unwrap();
        assert_eq!(decoded, small);

        let large = vec!["world_bank_gdp_growth_2025".to_string(); 200];
        let env_big = protocol::encode_envelope(
            &large,
            WireFormat::Binary,
            9,
            3,
            4,
            CompressionCodec::Brotli,
        )
        .unwrap();
        assert_eq!(env_big.compression, CompressionCodec::Brotli);
        let decoded_big: Vec<String> = protocol::decode_envelope(&env_big).unwrap();
        assert_eq!(decoded_big, large);

        let (_, compressed) = protocol::maybe_compress_gzip(&vec![0u8; 4096]).unwrap();
        assert!(matches!(
            protocol::decompress_bounded(CompressionCodec::Gzip, &compressed, 1024),
            Err(EconError::DecompressedTooLarge { limit: 1024 })
        ));
    }

    #[test]
    fn compact_binary_and_columnar_soa_brotli_roundtrip() {
        let obs = vec![
            Observation {
                obs_id: stable_obs_id(
                    "wb",
                    "USA",
                    None,
                    "NY.GDP.MKTP.CD",
                    NaiveDate::from_ymd_opt(2023, 12, 31).unwrap(),
                    Frequency::Annual,
                ),
                dataset_id: "wb".into(),
                country_iso3: "USA".into(),
                region_code: None,
                indicator_code: "NY.GDP.MKTP.CD".into(),
                observation_date: NaiveDate::from_ymd_opt(2023, 12, 31).unwrap(),
                publication_date: None,
                revision_date: None,
                value: Some(27_000.0),
                exact_value: None,
                currency: Some("USD".into()),
                unit: Unit::UsdBillions,
                frequency: Frequency::Annual,
                seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
                quality: DataQualityFlag::Observed,
                confidence_low: None,
                confidence_high: None,
                source_attribution: "World Bank".into(),
                dataset_version: 1,
            },
            Observation {
                obs_id: stable_obs_id(
                    "wb",
                    "USA",
                    None,
                    "NY.GDP.MKTP.CD",
                    NaiveDate::from_ymd_opt(2024, 12, 31).unwrap(),
                    Frequency::Annual,
                ),
                dataset_id: "wb".into(),
                country_iso3: "USA".into(),
                region_code: None,
                indicator_code: "NY.GDP.MKTP.CD".into(),
                observation_date: NaiveDate::from_ymd_opt(2024, 12, 31).unwrap(),
                publication_date: Some(NaiveDate::from_ymd_opt(2025, 2, 1).unwrap()),
                revision_date: None,
                value: None,
                exact_value: None,
                currency: Some("USD".into()),
                unit: Unit::UsdBillions,
                frequency: Frequency::Annual,
                seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
                quality: DataQualityFlag::Missing,
                confidence_low: None,
                confidence_high: None,
                source_attribution: "World Bank".into(),
                dataset_version: 2,
            },
        ];

        let batch = CompactSeriesBatch::from_observations(&obs);
        let bin = protocol::encode_compact_binary(&batch).unwrap();
        let batch_back = protocol::decode_compact_binary(&bin).unwrap();
        let back_bin = batch_back.into_observations();
        assert_eq!(back_bin.len(), 2);
        assert_eq!(back_bin[0].value, Some(27_000.0));
        assert_eq!(back_bin[1].value, None);

        let col = columnar::encode_columnar_ipc(&obs).unwrap();
        let back_col = columnar::decode_columnar_ipc(&col).unwrap();
        assert_eq!(back_col.len(), 2);
        assert_eq!(back_col[0].value, Some(27_000.0));
        assert_eq!(back_col[1].value, None);
        assert_eq!(back_col[1].publication_date, obs[1].publication_date);

        let mut tampered = col.clone();
        tampered[12] ^= 0xFF;
        assert!(matches!(
            columnar::decode_columnar_ipc(&tampered),
            Err(EconError::ChecksumMismatch { .. })
        ));

        let path = std::env::temp_dir().join(format!("orca-econ-test-{}.ocf", obs[0].obs_id));
        let sz = columnar::write_columnar_compressed(&path, &obs).unwrap();
        assert!(sz > 0);
        let ocf = columnar::read_columnar_compressed(&path).unwrap();
        assert_eq!(ocf.len(), 2);
        assert_eq!(ocf[1].publication_date, obs[1].publication_date);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn analytics_time_machine_anomaly_and_contagion_work_honestly() {
        assert_eq!(analytics::pct_change(Some(0.0), Some(10.0)), None);
        assert!((analytics::cagr(100.0, 121.0, 2.0).unwrap() - 10.0).abs() < 1e-9);
        let pts: Vec<(f64, f64)> = (0..500)
            .map(|i| (i as f64, (i as f64 * 0.1).sin()))
            .collect();
        let ds = analytics::lttb_downsample(&pts, 50);
        assert_eq!(ds.len(), 50);
        assert_eq!(ds.first(), pts.first());
        assert_eq!(ds.last(), pts.last());

        let base_obs: Vec<Observation> = (0..10)
            .map(|i| Observation {
                obs_id: format!("o{i}"),
                dataset_id: "d".into(),
                country_iso3: "IDN".into(),
                region_code: None,
                indicator_code: "CPI".into(),
                observation_date: NaiveDate::from_ymd_opt(2015 + i as i32, 12, 31).unwrap(),
                publication_date: None,
                revision_date: None,
                value: Some(if i == 9 {
                    18.0
                } else {
                    3.0 + (i % 3) as f64 * 0.2
                }),
                exact_value: None,
                currency: None,
                unit: Unit::Percent,
                frequency: Frequency::Annual,
                seasonal_adjustment: SeasonalAdjustment::NotAdjusted,
                quality: DataQualityFlag::Observed,
                confidence_low: None,
                confidence_high: None,
                source_attribution: "test".into(),
                dataset_version: 1,
            })
            .collect();
        let anoms = analytics::detect_anomalies(&base_obs, &analytics::AnomalyConfig::default());
        assert!(!anoms.is_empty());
        assert!(anoms[0].is_statistical_signal_only);

        let tm = analytics::point_in_time_series(
            &base_obs,
            NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        );
        assert_eq!(
            tm.status,
            analytics::VintageStatus::UnavailableNoPublicationDates
        );
        assert!(tm.observations.is_empty());

        let sim = analytics::ContagionSimulator::new(vec![analytics::DependencyEdge {
            from: "OIL".into(),
            to: "CPI_IDN".into(),
            weight: 0.4,
            channel: "Energy Pass-through".into(),
            assumption: "Illustrative pass-through elasticity".into(),
        }]);
        let res = sim.simulate(&analytics::ShockScenario {
            origin: "OIL".into(),
            shock_kind: analytics::ShockKind::SupplyDisruption,
            magnitude_pct: 20.0,
            damping: 0.8,
            max_hops: 2,
        });
        assert!(res.is_simulated);
        assert!(res
            .impacts
            .iter()
            .any(|i| i.node == "CPI_IDN" && i.impact_pct > 0.0));
    }

    #[test]
    fn geospatial_morton_lod_and_bbox_filter() {
        assert_eq!(geospatial::lod_resolution_for_zoom(1.0), 1);
        assert_eq!(geospatial::lod_resolution_for_zoom(8.0), 4);
        let idx = geospatial::GeoSpatialIndex::build(vec![
            geospatial::IndexedGeoPoint {
                id: "jkt".into(),
                label: "Jakarta".into(),
                coord: GeoCoord {
                    lat: -6.2,
                    lon: 106.8,
                },
                value: Some(42.0),
                precision: SourceSpatialPrecision::MarketPoint,
                is_proxy: false,
            },
            geospatial::IndexedGeoPoint {
                id: "nyc".into(),
                label: "New York".into(),
                coord: GeoCoord {
                    lat: 40.7,
                    lon: -74.0,
                },
                value: Some(80.0),
                precision: SourceSpatialPrecision::MarketPoint,
                is_proxy: false,
            },
        ]);
        let asia = idx.query_bbox(
            BoundingBox {
                min_lat: -15.0,
                min_lon: 90.0,
                max_lat: 15.0,
                max_lon: 145.0,
            },
            10,
        );
        assert_eq!(asia.len(), 1);
        assert_eq!(asia[0].id, "jkt");
        assert!(geospatial::tile_to_bbox(2, 3, 2).is_some());
    }
}
