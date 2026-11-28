# Homebrew cask 초안. 게시 전: teamBuzzle/homebrew-cozzle 탭 저장소를 만들고 Casks/cozzle.rb로 넣는다.
# version·sha256은 릴리스마다 바뀐다(SHA256SUMS.txt의 zip 해시). 탭이 생기면 release.yml에서 갱신을 자동으로 한다.
cask "cozzle" do
  version "0.1.0"
  sha256 "REPLACE_WITH_ZIP_SHA256"

  url "https://github.com/teamBuzzle/cozzle/releases/download/v#{version}/Cozzle-v#{version}-macos-universal.zip"
  name "Cozzle"
  desc "Agentic development environment for Claude Code and Codex"
  homepage "https://github.com/teamBuzzle/cozzle"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :monterey"

  app "Cozzle.app"

  zap trash: [
    "~/.config/cozzle",
  ]
end
