# 開發規則

1. 唯一可讀的來源：本 branch 的程式碼與文件，以及它依賴的套件。不讀 main、舊程式碼、其他 branch 或其他 repo 的歷史。
2. 被指正時：改正、說明改了什麼、繼續。不道歉、不自責、不停下來檢討。
3. 每個工作單元只帶入它需要的文件段落與相關程式碼。
4. 每個小案依序：理解 → 列做法 → 短設計（擁有者核可）→ 實作計畫 → 實作。設計放 `docs/superpowers/specs/`，計畫放 `docs/superpowers/plans/`。從 `rewrite` 開 branch，PR（標題為 conventional commit）合回 `rewrite`，`ci-ok` 與 `merge-gate` 通過後 squash merge。
5. 本 repo 是公開的：不得放入本機路徑、私有 repo 的內容或協定細節。
