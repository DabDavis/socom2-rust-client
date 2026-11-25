//! (lane vu1rest, N4) The skinned mesh natively: a CMesh visual's opening commands (`VuBatchProgram`,
//! `m_utype == 1`: 82 then 102) and the MSCNT continuation at 1656.
//!
//! **The flow.** Tag 82 (1568-1655) reads the batch's palette matrix (vf23-26, the batch's first four
//! quadwords), its header word (+4: `.x` the flags, `.w` the vertex count) and per vertex a 16-bit packed
//! position and normal pair (from vi01 + 5, two quadwords a vertex, ITOF15 times 10.0 times their own `.w`),
//! transformed through the matrix into the vertex buffer: on the first pass (flag bit 0 clear) to 40 (the
//! place saved at 37.x), the vertex's slot its pair's `.w` word; on a later pass (bit 0 set: another bone's
//! matrix) ADDED to what the buffer holds there (ACC starts from the buffer's vertex: `mulaw acc, old,
//! vf00w`). Either way it ends at the E bit (1655): the EE unpacks the next bone's batch and resumes at
//! 1656 (MSCNT), which reads XTOP again and, while flag bit 2 is clear (more bones), runs 1568 again; with
//! bit 2 set, 1663-1683 move the batch's UVs (+1 of each vertex: ITOF12 .xy) and colour (qw 338) beside the
//! blended positions and normals, and the command loop goes on (`b 876`). Tag 102 (1477-1509) then makes a
//! face normal per triangle record (the cross product of two edges, FTOI15) for tag 6's back-face test.
//!
//! **Timing** (`vu --example plan_dump` on the three recordings: 4,474 pc-1656 launches, 629 pc-873 ones
//! reaching 1568, every pair met): every register read is the newest value -- no conditional branch reads a
//! VI the pair before wrote, no Q, P or flag is read. The I register is 10.0 from 1590/1625's LOI (each
//! pass loads it before its first MULI). Within a pair the upper reads before the lower writes (1605's
//! `maddw.xyz vf27 | lq vf19`, 1609's `itof15.xyz vf19, vf19 | lq vf20`, 1648's `maddz.xyz vf28 | lq vf19`).
//!
//! **Held**: the recordings (`tests/native_handlers.rs`: every tag 82/102 invocation and every pc-1656
//! launch's continuation) and live on `--play` with SEALs on screen.

use super::rest::{M, W, XY, XYZ, XYZW, Z, ZW, bc, mr32, outer, plant};
use super::{Cx, Next, SKIN, TABLE};
use crate::float::hw;
use crate::native::Refusal;

pub const TAG82: u32 = TABLE + 82;
pub const TAG102: u32 = TABLE + 102;

/// 10.0: 1590's and 1625's LOI.
const TEN: u32 = 0x4120_0000;

/// Tag 82 (966 `b 1568`, 967): one bone's batch, ending the launch at the E bit (1655).
pub fn tag82(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.steps += 2;
    bone(M::new(cx))
}

/// 1568-1656: the batch at vi01 through its matrix into the vertex buffer; the launch's end (1656, the E
/// bit's delay slot).
fn bone(mut m: M) -> Result<Next, Refusal> {
    m.svi(4, m.vi(1)); // 1568 iaddi vi04, vi01, 0
    m.svi(2, m.vi(1) + 5); // 1569 iaddiu vi02, vi01, 5
    for r in 23..27 {
        m.lqi(r, 4); // 1570-1573 lqi.xyzw vf23-26, (vi04++)
    }
    let v = m.ilwr(4, 0); // 1574 ilwr.x vi05, (vi04): the flags
    m.svi(5, v);
    let v = m.ilwr(4, 3); // 1575 ilwr.w vi10, (vi04): the vertex count
    m.svi(10, v);
    let v = m.ilwr(2, 3); // 1576 ilwr.w vi04, (vi02): the first vertex's slot
    m.svi(4, v);
    m.svi(7, 1); // 1577
    m.svi(7, m.vi(5) & m.vi(7)); // 1578; 1579
    m.n(14); // 1568-1581 (1580 ibgtz vi07, 1617; 1581)
    if m.vs(7) > 0 {
        return blend(m);
    }
    // the first bone: into the buffer at 40
    m.svi(3, 40); // 1582
    m.isw(0, 37, 0, 40); // 1583 isw.x vi03, 37(vi00)
    m.svi(6, m.vi(3) + m.vi(4)); // 1584
    m.svi(9, m.vi(10)); // 1585 iadd vi09, vi00, vi10
    m.lqd(19, XYZW, 2, 0); // 1586, 1587; 1588, 1589
    m.lqd(20, XYZW, 2, 1);
    let r = hw::itof4(m.vf(19), 15); // 1590 itof15.xyz vf19, vf19 | loi 10.0
    m.put(19, XYZ, r);
    if plant() != 3 {
        m.cx.s.i = TEN;
    }
    let r = hw::itof4(m.vf(20), 15); // 1591 itof15.xyzw vf20, vf20; 1592, 1593
    m.put(20, XYZW, r);
    let r = hw::mul4(m.vf(19), m.i()); // 1594 muli.xyz vf19, vf19, i
    m.fm(19, XYZ, r);
    m.cx.s.i = TEN;
    m.n(13); // 1582-1594
    loop {
        // 1595-1597 NOP/NOP
        let r = hw::mul4(m.vf(19), bc(m.vf(20), 3)); // 1598 mulw.xyz vf19, vf19, vf20w | iaddiu vi02, vi02, 2
        m.fm(19, XYZ, r);
        m.svi(2, m.vi(2) + 2);
        let r = hw::mul4(m.vf(20), bc(m.vf(20), 3)); // 1599 mulw.xyz vf20, vf20, vf20w | isubiu vi10, vi10, 1
        m.fm(20, XYZ, r);
        m.svi(10, m.vi(10).wrapping_sub(1));
        let v = m.ilwr(2, 3); // 1600 ilwr.w vi04, (vi02); 1601
        m.svi(4, v);
        let (p, n) = (m.vf(19), m.vf(20));
        let a = hw::mul4(m.vf(23), bc(p, 0)); // 1602 mulax.xyz acc, vf23, vf19x
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(24), bc(p, 1)); // 1603 madday.xyz acc, vf24, vf19y
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(25), bc(p, 2)); // 1604 maddaz.xyz acc, vf25, vf19z
        m.fa(XYZ, a);
        let r = hw::madd4(m.acc(), m.vf(26), bc(n, 3)); // 1605 maddw.xyz vf27, vf26, vf20w | lq vf19, 0(vi02)
        m.fm(27, XYZ, r);
        m.lqd(19, XYZW, 2, 0);
        let a = hw::mul4(m.vf(23), bc(n, 0)); // 1606 mulax.xyz acc, vf23, vf20x
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(24), bc(n, 1)); // 1607 madday.xyz acc, vf24, vf20y
        m.fa(XYZ, a);
        let r = hw::madd4(m.acc(), m.vf(25), bc(n, 2)); // 1608 maddz.xyz vf28, vf25, vf20z
        m.fm(28, XYZ, r);
        let r = hw::itof4(m.vf(19), 15); // 1609 itof15.xyz vf19, vf19 | lq vf20, 1(vi02); 1610
        m.lqd(20, XYZW, 2, 1);
        m.put(19, XYZ, r);
        m.sqr(27, XYZ, 6, 0); // 1611 sq.xyz vf27, 0(vi06)
        m.sqr(28, XYZ, 6, 1); // 1612 sq.xyz vf28, 1(vi06)
        let r = hw::mul4(m.vf(19), m.i()); // 1613 muli.xyz vf19, vf19, i | ibne vi10, vi00, 1595
        m.fm(19, XYZ, r);
        let r = hw::itof4(m.vf(20), 15); // 1614 itof15.xyzw vf20, vf20 | iadd vi06, vi03, vi04 (the delay slot)
        m.put(20, XYZW, r);
        m.svi(6, m.vi(3) + m.vi(4));
        m.n(20); // 1595-1614
        if m.vi(10) == 0 {
            break;
        }
    }
    m.done();
    m.n(4); // 1615 b 1655, 1616, 1655 (the E bit), 1656
    Ok(Next::End(SKIN))
}

/// 1617-1656: a later bone: each vertex's transformed position and normal ADDED to the buffer's (the
/// buffer's place from 37.x), the slot read a vertex ahead (vi12).
fn blend(mut m: M) -> Result<Next, Refusal> {
    let v = m.ilw(0, 37, 0); // 1617 ilw.x vi03, 37(vi00); 1618
    m.svi(3, v);
    m.lqd(19, XYZW, 2, 0); // 1619, 1620
    m.lqd(20, XYZW, 2, 1);
    m.svi(6, m.vi(3) + m.vi(4)); // 1621; 1622
    m.lqd(29, XYZW, 6, 0); // 1623, 1624
    m.lqd(30, XYZW, 6, 1);
    m.n(8);
    let v0 = m.vf(0);
    loop {
        let r = hw::itof4(m.vf(19), 15); // 1625 itof15.xyz vf19, vf19 | loi 10.0
        m.put(19, XYZ, r);
        m.cx.s.i = TEN;
        let r = hw::itof4(m.vf(20), 15); // 1626 itof15.xyzw vf20, vf20; 1627, 1628
        m.put(20, XYZW, r);
        let r = hw::mul4(m.vf(19), m.i()); // 1629 muli.xyz vf19, vf19, i; 1630, 1631
        m.fm(19, XYZ, r);
        let a = hw::mul4(m.vf(29), bc(v0, 3)); // 1632 mulaw.xyz acc, vf29, vf00w
        m.fa(XYZ, a);
        let r = hw::mul4(m.vf(19), bc(m.vf(20), 3)); // 1633 mulw.xyz vf19, vf19, vf20w; 1634-1636
        m.fm(19, XYZ, r);
        let p = m.vf(19);
        let a = hw::madd4(m.acc(), m.vf(23), bc(p, 0)); // 1637 maddax.xyz acc, vf23, vf19x
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(24), bc(p, 1)); // 1638 madday.xyz acc, vf24, vf19y | iaddiu vi02, vi02, 2
        m.fa(XYZ, a);
        m.svi(2, m.vi(2) + 2);
        let a = hw::madd4(m.acc(), m.vf(25), bc(p, 2)); // 1639 maddaz.xyz acc, vf25, vf19z
        m.fa(XYZ, a);
        let r = hw::madd4(m.acc(), m.vf(26), bc(m.vf(20), 3)); // 1640 maddw.xyz vf27, vf26, vf20w | ilwr.w vi04, (vi02)
        m.fm(27, XYZ, r);
        let v = m.ilwr(2, 3);
        m.svi(4, v);
        let a = hw::mul4(m.vf(30), bc(v0, 3)); // 1641 mulaw.xyz acc, vf30, vf00w
        m.fa(XYZ, a);
        let r = hw::mul4(m.vf(20), bc(m.vf(20), 3)); // 1642 mulw.xyz vf20, vf20, vf20w; 1643
        m.fm(20, XYZ, r);
        m.svi(12, m.vi(3) + m.vi(4)); // 1644 iadd vi12, vi03, vi04; 1645
        let n = m.vf(20);
        let a = hw::madd4(m.acc(), m.vf(23), bc(n, 0)); // 1646 maddax.xyz acc, vf23, vf20x | isubiu vi10, vi10, 1
        m.fa(XYZ, a);
        m.svi(10, m.vi(10).wrapping_sub(1));
        let a = hw::madd4(m.acc(), m.vf(24), bc(n, 1)); // 1647 madday.xyz acc, vf24, vf20y | sq.xyz vf27, 0(vi06)
        m.fa(XYZ, a);
        m.sqr(27, XYZ, 6, 0);
        let r = hw::madd4(m.acc(), m.vf(25), bc(n, 2)); // 1648 maddz.xyz vf28, vf25, vf20z | lq vf19, 0(vi02)
        m.fm(28, XYZ, r);
        m.lqd(19, XYZW, 2, 0);
        m.lqd(29, XYZW, 12, 0); // 1649 lq vf29, 0(vi12)
        m.lqd(20, XYZW, 2, 1); // 1650 lq vf20, 1(vi02)
        m.lqd(30, XYZW, 12, 1); // 1651 lq vf30, 1(vi12)
        m.sqr(28, XYZ, 6, 1); // 1652 sq.xyz vf28, 1(vi06)
        m.svi(6, m.vi(12)); // 1653 ibne vi10, vi00, 1625; 1654 iadd vi06, vi00, vi12 (its delay slot)
        m.n(30); // 1625-1654
        if m.vi(10) == 0 {
            break;
        }
    }
    m.done();
    m.n(2); // 1655 (the E bit), 1656
    Ok(Next::End(SKIN))
}

/// The continuation (an MSCNT at 1656, or a dispatch whose jump lands there): 1656 NOP/NOP, 1657 `xtop
/// vi01`, 1658 `iaddiu vi07, vi00, 4`, 1659 `iand vi07, vi05, vi07` (vi05: the last bone's flags), 1660,
/// 1661 `ibeq vi07, vi00, 1568`, 1662: another bone (the launch ends at 1655 again), or the batch's UVs and
/// colour beside the blended vertices and on to the next command.
pub fn resume(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(1, m.cx.s.top);
    m.svi(7, 4);
    m.svi(7, m.vi(5) & m.vi(7));
    m.n(7);
    if m.vi(7) == 0 {
        return bone(m);
    }
    let v = m.ilw(0, 37, 0); // 1663 ilw.x vi02, 37(vi00)
    m.svi(2, v);
    m.svi(3, m.vi(1) + 4); // 1664
    m.lqd(28, XYZW, 0, 338); // 1665 lq vf28, 338(vi00): the colour
    m.n(3);
    let v0 = m.vf(0);
    loop {
        m.lqd(27, XYZW, 3, 1); // 1666 lq vf27, 1(vi03)
        m.lqd(30, XYZW, 2, 1); // 1667 lq vf30, 1(vi02)
        m.lqd(29, XYZW, 2, 0); // 1668 lq vf29, 0(vi02)
        m.svi(2, m.vi(2) + 2); // 1669
        let r = hw::mul4(v0, bc(m.vf(30), 2)); // 1670 mulz.w vf30, vf00, vf30z | isubiu vi09, vi09, 1
        m.fm(30, W, r);
        m.svi(9, m.vi(9).wrapping_sub(1));
        let r = hw::add4(v0, bc(m.vf(30), 1)); // 1671 addy.z vf30, vf00, vf30y
        m.fm(30, Z, r);
        let r = hw::itof4(m.vf(27), 12); // 1672 itof12.xy vf27, vf27; 1673, 1674
        m.put(27, XY, r);
        let l = mr32(m.vf(30)); // 1675 mr32.w vf29, vf30
        m.put(29, W, l);
        m.sqr(27, XY, 3, 1); // 1676 sq.xy vf27, 1(vi03)
        m.sqr(30, ZW, 3, 1); // 1677 sq.zw vf30, 1(vi03)
        m.sqr(28, XYZW, 3, 2); // 1678
        m.sqr(29, XYZW, 3, 0); // 1679
        m.svi(3, m.vi(3) + 3); // 1680 ibne vi09, vi00, 1666; 1681 iaddiu vi03, vi03, 3 (its delay slot)
        m.n(16);
        if m.vi(9) == 0 {
            break;
        }
    }
    m.n(2); // 1682 b 876, 1683
    m.next()
}

/// Tag 102 (986 `b 1477`): per triangle record (+2.x the list's offset, .w the count; three vertex offsets a
/// record) the face's normal -- the cross product of the edges from the second vertex, FTOI15 -- into the
/// record's second quadword.
pub fn tag102(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    let v = m.ilw(1, 2, 0); // 1477 ilw.x vi04, 2(vi01)
    m.svi(4, v);
    m.svi(3, m.vi(1) + 4); // 1478
    m.svi(4, m.vi(4) + m.vi(1)); // 1479
    let v = m.ilw(1, 2, 3); // 1480 ilw.w vi13, 2(vi01)
    m.svi(13, v);
    let v = m.ilw(4, 0, 0); // 1481-1483
    m.svi(5, v);
    let v = m.ilw(4, 0, 1);
    m.svi(6, v);
    let v = m.ilw(4, 0, 2);
    m.svi(7, v);
    m.svi(5, m.vi(3) + m.vi(5)); // 1484; 1485
    m.lqd(17, XYZW, 5, 0); // 1486
    m.svi(6, m.vi(3) + m.vi(6)); // 1487
    m.lqd(18, XYZW, 6, 0); // 1488
    m.svi(7, m.vi(3) + m.vi(7)); // 1489
    m.lqd(19, XYZW, 7, 0); // 1490; 1491, 1492
    m.n(2 + 16);
    loop {
        let r = hw::sub4(m.vf(17), m.vf(18)); // 1493 sub.xyz vf26, vf17, vf18 | iaddi vi13, vi13, -1
        m.fm(26, XYZ, r);
        m.svi(13, m.vi(13).wrapping_sub(1));
        let r = hw::sub4(m.vf(19), m.vf(18)); // 1494 sub.xyz vf28, vf19, vf18 | iaddi vi04, vi04, 2; 1495
        m.fm(28, XYZ, r);
        m.svi(4, m.vi(4) + 2);
        let v = m.ilw(4, 0, 0); // 1496, 1497
        m.svi(5, v);
        let v = m.ilw(4, 0, 1);
        m.svi(6, v);
        let (a, b) = outer(m.vf(28), m.vf(26)); // 1498 opmula.xyz acc, vf28, vf26 | ilw.z vi07, 0(vi04)
        let r = hw::mul4(a, b);
        m.fa(XYZ, r);
        let v = m.ilw(4, 0, 2);
        m.svi(7, v);
        let (a, b) = outer(m.vf(26), m.vf(28)); // 1499 opmsub.xyz vf29, vf26, vf28
        let r = hw::msub4(m.acc(), a, b);
        m.fm(29, XYZ, r);
        m.svi(5, m.vi(3) + m.vi(5)); // 1500
        m.lqd(17, XYZW, 5, 0); // 1501
        m.svi(6, m.vi(3) + m.vi(6)); // 1502
        let r = hw::ftoi4(m.vf(29), 15); // 1503 ftoi15.xyz vf29, vf29 | lq vf18, 0(vi06)
        m.lqd(18, XYZW, 6, 0);
        m.put(29, XYZ, r);
        m.svi(7, m.vi(3) + m.vi(7)); // 1504
        m.lqd(19, XYZW, 7, 0); // 1505
        m.sqr(29, XYZW, 4, -1); // 1506 ibgtz vi13, 1493; 1507 sq.xyzw vf29, -1(vi04) (its delay slot)
        m.n(15);
        if m.vs(13) <= 0 {
            break;
        }
    }
    m.n(2); // 1508 b 876, 1509
    m.next()
}
