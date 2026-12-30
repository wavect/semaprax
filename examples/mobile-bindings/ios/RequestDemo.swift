import SemapraxMobile
import SwiftUI

@main
struct RequestDemo: App {
    var body: some Scene {
        WindowGroup {
            Text(checkTicket() ? "Ticket 2 complete" : "Binding check failed")
                .font(.title2)
                .padding()
        }
    }

    private func checkTicket() -> Bool {
        do {
            _ = try Semaprax.step(0, 0, 0)
            return false
        } catch let failure as SemapraxFailure {
            guard failure.domain == 1, failure.code == 1 else { return false }
        } catch {
            return false
        }

        do {
            let waiting = try Semaprax.step(0, 0, 2)
            guard waiting == 9, try Semaprax.step(waiting, 2, 1) == waiting else {
                return false
            }
            return try Semaprax.step(waiting, 2, 2) == 10
        } catch {
            return false
        }
    }
}
