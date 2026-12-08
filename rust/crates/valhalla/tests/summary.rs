//! Port of `test/summary.cc`: the maneuver, leg and osrm step times of a utrecht route add up.
//! The C++ runs `ParseApi` and the loki, thor and odin workers by hand; the actor does the same
//! and leaves the narrated request in `api`.
#![allow(clippy::too_many_lines)]

mod common;

use common::{fixture_dir, make_config};
use proto::Api;
use proto::options::Format;
use serde_json::Value;
use valhalla::Actor;

fn expect_near(actual: f64, expected: f64, margin: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= margin,
        "{what}: {actual} is not within {margin} of {expected}"
    );
}

fn seconds(cost: Option<&proto::trip_leg::Cost>) -> f64 {
    cost.map_or(0.0, |c| c.seconds)
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn summary_test_time_summary() {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let conf = make_config(dir.to_str().unwrap(), &[]);
    let mut actor = Actor::new(&conf, None).unwrap();
    let request = r#"{"locations":[{"lat":52.114622,"lon":5.131816},{"lat":52.048267,"lon":5.074825}],"costing":"auto",
          "filters":{"attributes":["shape_attributes.time"],"action":"include"}}"#;
    let mut response = Api::default();
    actor.route(request, None, Some(&mut response)).unwrap();

    let trip = response.trip.as_ref().unwrap();
    let leg = &trip.routes[0].legs[0];
    test_utils::encoded_shape_equality(
        &leg.shape,
        "ibykbB}afxHWge@oAqh@y@sZoPy[{HuMeHmMgDgSq@iFS{@sDsIgAz@iR`LoHlEyIjFcSfF{P}@gJAmL{MqNkLaReSuUc^cIcPsIeUoOkf@sRqs@mKgg@_Qs~@kMy|@wHi{@sC__@y@{_@|@g^fEs_@lI}^lJaX|NqWjMyNpa@gYbk@yUto@_WnvAmn@~l@uVnc@mRdGcDnNaHza@kSfg@cUjqBs{@pdB}w@jrDsyAv`C}|@dZqKlWuL~{B}_Ajf@yOhgAy`@lr@q^fj@cYzp@qa@j]aU|ZaTv`@g[vmAobAjXyNp\\_PbPmAtTnA|UrJjNjKzMbQfM`XzKtZz\\p_BtQfbA~NhcAdJfj@~~@roEvn@dmC~DdPpKiJ~N_MdNsJdOkIbNmFx^iDlP\\hOdAdOpDzCnApChAnGhCbOvJlQjPdL`LfYnZpgAhnAd|@t{@xZlSne@x\\xaBfdAnd@xZ|uBjtAvKjHdkAfw@fWzNvJrF~IdGxLrIpLlIrSjQ`PdRbNlTlPzZvPjc@fK`Zbg@d{A~Pph@hXvv@tMb^j[zs@~Qz]jMnTtRx[nh@pu@~UzZ`UtZr^tc@na@tf@fYrZx`@j^n_@`X~]tSzyAzl@~|@l]~}Avm@zjAdd@|y@hZbgApa@rStJbJjIjElGpDnHhIzTxHjXrB`Mv@zZIzb@u@hXeQ~qBm_@`vDap@baFsHvm@sE|SsFzX_Kjd@eIj\\mHnXwHzZ{DrQqDzS{ApLyBp\\]dEYtDGtCb@jE|@zCxBxDtHfBno@pOr[hEbT|A`LWbGWhJeB`C]`S{EpWqKtHyDjeB}t@hViFpKk@|MtAnSdH~VdS~Wld@dKfSnJfWtIpa@b\\~yBrChQhGlVrH`UpLpV~@jBrCnGdInUdGjZ|Ejd@|Ala@dAxa@@d_@{Apc@kB`_@aCx^iAfKiBzKqB~LwCnQwHb]cHvWiHdU}[nz@kEbLaP`a@|F|GxDdFrl@~{@|n@``Ahi@~v@pUt_@dg@h~@b{@jaBj\\dp@bYjg@fWdd@vGnL}OtnAqCtd@uB`OaR~uAq@lDoCfMaC`NaAjFsAjKu@pHcCxUSlJ{ClXmB`H}@nF[fFIzHp@nH|CtKxDrGpDlC~WdO|CxBE~TaKh}@sVaLyBbAsFlh@A`FMt`@c@xC",
        1.0,
    )
    .unwrap();

    // loop over all routes all legs
    let directions = response.directions.as_ref().unwrap();
    for (route, trip_route) in directions.routes.iter().zip(&trip.routes) {
        for (leg, trip_leg) in route.legs.iter().zip(&trip_route.legs) {
            // accumulate the maneuvers for a leg
            let mut accumulated_time = 0.0;
            let mut accumulated_transition_time = 0.0;
            let mut accumulated_edge_time = 0.0;
            let shape_times = &trip_leg.shape_attributes.as_ref().unwrap().time;
            for maneuver in &leg.maneuver {
                let maneuver_time = maneuver.time;
                accumulated_time += maneuver_time;
                // the transition times are less than or equal to the maneuver time
                let transition_time: f64 = (maneuver.begin_path_index..maneuver.end_path_index)
                    .map(|n| {
                        seconds(
                            trip_leg.node[n as usize]
                                .cost
                                .as_ref()
                                .and_then(|c| c.transition_cost.as_ref()),
                        )
                    })
                    .sum();
                assert!(transition_time <= maneuver_time);
                // the on edge times plus the transition times add up to the maneuver time
                let edge_time_ms: f64 = (maneuver.begin_shape_index..maneuver.end_shape_index)
                    .map(|s| f64::from(shape_times[s as usize]))
                    .sum();
                expect_near(
                    edge_time_ms / 1000.0 + transition_time,
                    maneuver_time,
                    0.2,
                    "maneuver time",
                );
                accumulated_transition_time += transition_time;
                accumulated_edge_time += edge_time_ms / 1000.0;
            }
            let summary_time = leg.summary.as_ref().unwrap().time;
            // the end of the trip path is the same as the leg's
            assert_eq!(
                seconds(
                    trip_leg
                        .node
                        .last()
                        .unwrap()
                        .cost
                        .as_ref()
                        .and_then(|c| c.elapsed_cost.as_ref())
                ),
                summary_time
            );
            // the maneuvers add up to the leg
            assert_eq!(accumulated_time, summary_time);
            // some transition costs along the way
            assert!(accumulated_transition_time > 0.0);
            // the edge time plus the transition time add up to the leg time
            expect_near(
                accumulated_edge_time + accumulated_transition_time,
                accumulated_time,
                0.16,
                "leg time",
            );
        }
    }

    // the json
    let json: Value = serde_json::from_slice(&tyr::serialize_directions(&mut response)).unwrap();
    for leg in json["trip"]["legs"].as_array().unwrap() {
        let accumulated_time: f64 = leg["maneuvers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["time"].as_f64().unwrap())
            .sum();
        expect_near(
            accumulated_time,
            leg["summary"]["time"].as_f64().unwrap(),
            0.01,
            "json leg time",
        );
    }

    // the osrm json
    response.options.as_mut().unwrap().format = Format::Osrm as i32;
    let json: Value = serde_json::from_slice(&tyr::serialize_directions(&mut response)).unwrap();
    for route in json["routes"].as_array().unwrap() {
        // accumulate the steps over all the legs
        let mut accumulated_time = 0.0;
        let mut accumulated_transition_time = 0.0;
        for leg in route["legs"].as_array().unwrap() {
            for step in leg["steps"].as_array().unwrap() {
                let duration = step["duration"].as_f64().unwrap();
                accumulated_time += duration;
                // the accumulated transition durations are less than the step duration
                let transition_time: f64 = step["intersections"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|i| i.get("duration").and_then(Value::as_f64))
                    .sum();
                assert!(transition_time <= duration);
                accumulated_transition_time += transition_time;
            }
        }
        expect_near(
            accumulated_time,
            route["duration"].as_f64().unwrap(),
            0.01,
            "osrm route duration",
        );
        assert!(accumulated_transition_time > 0.0);
    }
}
