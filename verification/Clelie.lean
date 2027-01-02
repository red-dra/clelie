/- The owner executes only this file, never a proof supplied with an edit.
   No external packages, native_decide, axioms or proof placeholders. -/
set_option warningAsError true

namespace Clelie

-- In the default crew, an external turn can inspect but cannot command.
-- Owner shell trust is a separate opt-in limited to that shell's own results.
def authorize (grant privileged external ownerShell shellOrigin effect inspect ownerTool : Bool) :=
  grant && (privileged || (!effect && !inspect)) &&
    (!external || !effect || (ownerShell && shellOrigin && ownerTool))

theorem externalCrew (g p origin inspect ownerTool : Bool) :
    authorize g p true false origin true inspect ownerTool = false := by
  simp [authorize]

theorem quarantine (g external trust src inspect ownerTool : Bool) :
    authorize g false external trust src true inspect ownerTool = false := by
  simp [authorize]

-- 0 queued, 1 permanent, other task states ineligible. Time zero denotes
-- no previous pass. The left task has the smaller id and wins an exact tie.
def eligible (kind : Nat) (allow : Bool) := kind == 0 || (kind == 1 && allow)

def pick (a b ta tb : Nat) (allow : Bool) : Nat :=
  if eligible a allow then
    if !eligible b allow || a < b || (a == b && ta <= tb) then 1 else 2
  else if eligible b allow then 2 else 0

theorem queueFirst (ta tb : Nat) (allow : Bool) :
    pick 0 1 ta tb allow = 1 ∧ pick 1 0 ta tb allow = 2 := by
  cases allow <;> simp [pick, eligible]

theorem oldestFirst (ta tb : Nat) :
    pick 1 1 ta tb true = if ta ≤ tb then 1 else 2 := by
  simp [pick, eligible]

theorem permanentReady (other ta tb : Nat) :
    pick 1 other ta tb true ≠ 0 ∧ pick other 1 ta tb true ≠ 0 := by
  simp [pick, eligible]
  grind

-- Merge is terminal for a PR. A map has one entry per pull number.
def record (merged observed : Bool) := merged || observed
def point (merged author : Bool) : Nat := if merged && author then 1 else 0

theorem onceMerged (observed : Bool) : point (record true observed) true = 1 := by
  simp [point, record]

theorem noCredit (merged : Bool) : point merged false = 0 ∧ point false true = 0 := by
  simp [point]

-- A successful workflow must be linked to the tested revision. Manual
-- submissions require the owner. Auto additionally requires a non-author.
def release (spec checks same manual approved independent : Bool) :=
  spec && checks && same && approved && (manual || independent)

theorem checkedRelease (s c r m a i : Bool) (h : release s c r m a i) :
    s ∧ c ∧ r ∧ a ∧ (m ∨ i) := by
  simp [release, and_assoc] at h
  exact h

-- Recovery retries a single inference, never the surrounding tool loop.
def retry (transient retried delivered : Bool) :=
  transient && !retried && !delivered

theorem retryBound (t r d : Bool) (h : retry t r d) :
    t = true ∧ r = false ∧ d = false ∧ retry t true d = false := by
  simp [retry, and_assoc] at h ⊢
  exact h

-- Circuit without custom buildings. Index by site id, not route position.
def target (site : Nat) : Nat := [3, 2, 0, 1][site]?.getD 2
def streak (chain next site : Nat) : Nat :=
  if next = site ∧ chain > 0 then chain + 1 else 1
def advance (chain next site : Nat) := streak chain next site % 4
def cycles (chain next site old : Nat) :=
  min 1000000 (old + if streak chain next site = 4 then 1 else 0)
def energy (charge site index : Nat) (complete : Bool) :=
  min 9 (charge + (if target site = index then 1 else 0) + (if complete then 1 else 0))

theorem cycleIff (chain next site : Nat) (h : chain < 4) :
    advance chain next site = 0 ↔ chain = 3 ∧ next = site := by
  unfold advance streak
  split <;> omega

theorem cyclesBounded (chain next site old : Nat) (h : old ≤ 1000000) :
    old ≤ cycles chain next site old ∧ cycles chain next site old ≤ 1000000 := by
  unfold cycles
  split <;> omega

theorem routeOrder : target 2 = 0 ∧ target 0 = 3 ∧ target 3 = 1 ∧ target 1 = 2 := by
  decide

theorem energyCap (charge site index : Nat) (complete : Bool) :
    energy charge site index complete ≤ 9 := by
  exact Nat.min_le_left _ _

-- Source zero means no spend. Positive indices are one-based, tied by id.
def source (a b c d : Nat) : Nat :=
  if a+b+c+d = 0 then 0
  else if a ≥ b ∧ a ≥ c ∧ a ≥ d then 1
  else if b ≥ c ∧ b ≥ d then 2
  else if c ≥ d then 3 else 4

def balance (a b c d i : Nat) : Nat :=
  if i = 1 then a else if i = 2 then b else if i = 3 then c else d

theorem spendMax (a b c d : Nat) :
    balance a b c d (source a b c d) = max a (max b (max c d)) ∧
    (source a b c d = 0 ↔ a+b+c+d = 0) := by
  unfold source
  repeat' split
  all_goals simp [balance] <;> omega

-- A sampled move commits atomically. Any rejected sample preserves the
-- start. This does not claim that samples detect all continuous collisions.
def commit (start finish : Nat) (samples : List Bool) :=
  if samples.all id then finish else start

theorem blocked (start finish : Nat) (samples : List Bool) (h : false ∈ samples) :
    commit start finish samples = start := by
  have rejected : samples.all id ≠ true := by
    intro accepted
    have := List.all_eq_true.mp accepted false h
    contradiction
  simp [commit, rejected]

def mayReduce (selected failed recent wrapped : Bool) : Bool :=
  selected && !failed && !recent && wrapped

theorem protectedEvidence (s f r w : Bool) (h : mayReduce s f r w = true) :
    s = true ∧ f = false ∧ r = false ∧ w = true := by
  cases s <;> cases f <;> cases r <;> cases w <;> simp_all [mayReduce]

def acceptsExchange (incumbent challenger bounded guarded : Bool) : Bool :=
  incumbent && challenger && bounded && !guarded

theorem scopedExchange (drop take slots count : Nat) (guarded : Bool)
    (h : acceptsExchange (decide (drop < slots)) (decide (slots ≤ take))
         (decide (take < count ∧ count ≤ 64)) guarded = true) :
    drop < take ∧ take < count ∧ count ≤ 64 ∧ guarded = false := by
  simp [acceptsExchange] at h
  obtain ⟨⟨⟨hd, hs⟩, ht, hc⟩, hg⟩ := h
  exact ⟨Nat.lt_of_lt_of_le hd hs, ht, hc, hg⟩

def mayOmit (interior boilerplate progress protectedLine : Bool) : Bool :=
  interior && boilerplate && progress && !protectedLine

theorem publicOmission (i b p g : Bool) (h : mayOmit i b p g = true) :
    i = true ∧ b = true ∧ p = true ∧ g = false := by
  cases i <;> cases b <;> cases p <;> cases g <;> simp_all [mayOmit]

end Clelie
open Clelie

#print axioms externalCrew
#print axioms quarantine
#print axioms queueFirst
#print axioms oldestFirst
#print axioms permanentReady
#print axioms onceMerged
#print axioms noCredit
#print axioms checkedRelease
#print axioms retryBound
#print axioms protectedEvidence
#print axioms scopedExchange
#print axioms publicOmission
#print axioms cycleIff
#print axioms cyclesBounded
#print axioms routeOrder
#print axioms energyCap
#print axioms spendMax
#print axioms blocked

def bit (n i : Nat) := n.testBit i
def digits (size : Nat) (f : Nat → Nat) :=
  String.mk ((List.range size).map fun i => Char.ofNat (48 + f i))

def main : IO Unit := do
  -- Decimal encodings keep the Rust fixtures small and diffable.
  IO.println ("auth " ++ digits 224 fun n =>
    let t := n % 7
    (authorize (bit (n/7) 0) (bit (n/7) 1) (bit (n/7) 2) (bit (n/7) 3)
      (bit (n/7) 4) (t >= 2) (t == 1) (t == 2)).toNat)
  IO.println ("pick " ++ digits (7*7*3*3*2) fun n =>
    pick (n%7) (n/7%7) (n/49%3) (n/147%3) (n >= 441))
  IO.println ("points " ++ digits (6*6*4) fun n =>
    point (n%6 == 5) (bit (n/36) 0) + point (n/6%6 == 5) (bit (n/36) 1))
  IO.println ("retry " ++ digits 8 fun n =>
    (retry (bit n 0) (bit n 1) (bit n 2)).toNat)
  IO.println ("context " ++ digits 16 fun n =>
    (mayReduce (bit n 0) (bit n 1) (bit n 2) (bit n 3)).toNat)
  IO.println ("exchange " ++ digits 16 fun n =>
    (acceptsExchange (bit n 0) (bit n 1) (bit n 2) (bit n 3)).toNat)
  IO.println ("handoff " ++ digits 16 fun n =>
    (mayOmit (bit n 0) (bit n 1) (bit n 2) (bit n 3)).toNat)
  IO.println ("release " ++ digits 64 fun n =>
    (release (bit n 0) (bit n 1) (bit n 2) (bit n 3) (bit n 4) (bit n 5)).toNat)
  IO.println ("spend " ++ digits 10000 fun n => source (n%10) (n/10%10) (n/100%10) (n/1000))
  IO.println ("moves " ++ digits 128 fun n => commit 0 1 ((List.range 7).map (bit n)))
  let mut cases := #[]
  for i in [:64] do
    let (chain, next, site) := (i/16, i/4%4, i%4)
    let finished := streak chain next site == 4
    for initial in [0,8,9] do
      for old in [0,999999,1000000] do
        let charges := (List.range 4).map fun j => energy initial site j finished
        cases := cases.push ([chain, next, site, initial, old, target site,
          advance chain next site, cycles chain next site old, finished.toNat,
          (next == site && chain > 0).toNat] ++ charges)
  IO.println ("activate " ++ toString cases.toList)
