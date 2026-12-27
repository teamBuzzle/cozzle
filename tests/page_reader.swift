// The system web view for tests/page_reader.js: loads a page, runs a script in it and prints the answer.
// No window, no stored data.
import WebKit

struct Job: Decodable {
    let runtime: String
    let steps: String
}

final class Runner: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let steps: String

    init(_ job: Job) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let script = WKUserScript(source: job.runtime, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        configuration.userContentController.addUserScript(script)
        view = WKWebView(frame: NSRect(x: 0, y: 0, width: 1000, height: 700), configuration: configuration)
        steps = job.steps
        super.init()
        view.navigationDelegate = self
    }

    func webView(_ view: WKWebView, didFinish navigation: WKNavigation!) {
        view.callAsyncJavaScript(steps, arguments: [:], in: nil, in: .page) { result in
            switch result {
            case .success(let value):
                FileHandle.standardOutput.write((value as? String ?? "null").data(using: .utf8)!)
                exit(0)
            case .failure(let error):
                fail("\((error as NSError).userInfo)")
            }
        }
    }

    func webView(_ view: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        fail(error.localizedDescription)
    }
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

let job = try JSONDecoder().decode(Job.self, from: FileHandle.standardInput.readDataToEndOfFile())
let runner = Runner(job)
runner.view.load(URLRequest(url: URL(string: CommandLine.arguments[1])!))
RunLoop.main.run()
