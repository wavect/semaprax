namespace FrameMemory.ListExport

-- Most recent write first, including the two different narrow stores.
-- Each load observes the writes that precede it in the emitted action.
private def emptyLog (ws : List Write) (b : Nat) : List Write :=
  ⟨b + 16, 8, 0⟩ :: ⟨b + 8, 8, 0⟩ :: ⟨b, 8, 0⟩ :: ws

private def tagLog (ws : List Write) (b : Nat) : List Write :=
  ⟨b, 4, 1⟩ :: emptyLog ws b

private def headLog (ws : List Write) (b p : Nat) : List Write :=
  ⟨b + 8, 8, readLE (tagLog ws b) 8 p⟩ :: tagLog ws b

private def resultLog (ws : List Write) (b p : Nat) : List Write :=
  if p = 0 then emptyLog ws b
  else ⟨b + 16, 4, readLE (headLog ws b p) 4 (p + 12)⟩ :: headLog ws b p

end FrameMemory.ListExport
