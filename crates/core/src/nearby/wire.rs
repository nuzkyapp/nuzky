//! The connection between two devices of one account: TLS 1.3 in which both sides prove themselves with a key of their
//! own that the account names, so neither a stranger on the network nor another computer at the same address gets in.
//! Messages are JSON after their length; the bytes of a file follow the message that announces them.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use ring::signature::Ed25519KeyPair;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer, UnixTime,
};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::sign::CertifiedKey;
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, DistinguishedName, ServerConfig, ServerConnection,
    SignatureScheme, StreamOwned,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

/// A project's file with an hour of captions stays far below this.
const MAX_MESSAGE: usize = 64 << 20;
/// A read wakes this often to see whether it still has to wait.
const TICK: Duration = Duration::from_millis(500);
const CONNECT: Duration = Duration::from_secs(3);
/// The other side is gone when it neither sends nor takes anything for this long.
pub const SILENCE: Duration = Duration::from_secs(20);

/// The key this device proves itself with, new each time Nuzky starts and never written down.
pub struct Identity {
    key: Arc<CertifiedKey>,
    /// Its SHA-256 in hex, which the account tells the other devices.
    pub fingerprint: String,
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn fingerprint(key: &[u8]) -> String {
    Sha256::digest(key).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Identity {
    pub fn new() -> Result<Self> {
        let made = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new());
        let made = made.map_err(|_| anyhow::anyhow!("the system gave no random numbers"))?;
        let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.as_ref().to_vec()));
        let signing = provider().key_provider.load_private_key(private)?;
        let public = signing.public_key().context("the key has no public half")?;
        let fingerprint = fingerprint(&public);
        let key = CertifiedKey::new(vec![CertificateDer::from(public.to_vec())], signing);
        Ok(Self { key: Arc::new(key), fingerprint })
    }
}

/// Lets in who proves a key `known` accepts.
struct Known {
    provider: Arc<CryptoProvider>,
    known: Box<dyn Fn(&str) -> bool + Send + Sync>,
}

impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Known")
    }
}

impl Known {
    fn check(&self, key: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        if (self.known)(&fingerprint(key)) {
            return Ok(());
        }
        Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
    }

    fn signed(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let key = SubjectPublicKeyInfoDer::from(key.as_ref());
        verify_tls13_signature_with_raw_key(message, &key, signature, &self.provider.signature_verification_algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

const ONLY_TLS13: rustls::Error = rustls::Error::PeerIncompatible(rustls::PeerIncompatible::Tls12NotOffered);

impl ServerCertVerifier for Known {
    fn verify_server_cert(
        &self,
        key: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(key).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(ONLY_TLS13)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.signed(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

impl ClientCertVerifier for Known {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        key: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(key).map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(ONLY_TLS13)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.signed(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

enum Tls {
    Phone(Box<StreamOwned<ClientConnection, TcpStream>>),
    Computer(Box<StreamOwned<ServerConnection, TcpStream>>),
}

pub struct Wire {
    tls: Tls,
    /// The key the other side proved.
    pub peer: String,
}

/// How the computer answers.
pub fn server(me: &Identity, known: impl Fn(&str) -> bool + Send + Sync + 'static) -> Result<Arc<ServerConfig>> {
    let verifier = Arc::new(Known { provider: provider(), known: Box::new(known) });
    let config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_cert_resolver(Arc::new(rustls::server::AlwaysResolvesServerRawPublicKeys::new(me.key.clone())));
    Ok(Arc::new(config))
}

fn prepare(stream: &TcpStream) -> Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(TICK))?;
    stream.set_write_timeout(Some(SILENCE))?;
    Ok(())
}

fn proved(keys: Option<&[CertificateDer<'_>]>) -> Result<String> {
    Ok(fingerprint(keys.and_then(<[_]>::first).context("the other device proved no key")?))
}

impl Wire {
    /// Takes a phone's connection; it proves its key before anything else.
    pub fn accept(stream: TcpStream, config: Arc<ServerConfig>) -> Result<Self> {
        prepare(&stream)?;
        let mut tls = StreamOwned::new(ServerConnection::new(config)?, stream);
        handshake(|| tls.conn.complete_io(&mut tls.sock).map(|_| !tls.conn.is_handshaking()))?;
        let peer = proved(tls.conn.peer_certificates())?;
        Ok(Self { tls: Tls::Computer(Box::new(tls)), peer })
    }

    /// Connects to the computer at `address` that proves the key `key`.
    pub fn connect(address: SocketAddr, me: &Identity, key: &str) -> Result<Self> {
        let stream = TcpStream::connect_timeout(&address, CONNECT)?;
        prepare(&stream)?;
        let expected = key.to_owned();
        let verifier = Arc::new(Known { provider: provider(), known: Box::new(move |key| key == expected) });
        let config = ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_cert_resolver(Arc::new(rustls::client::AlwaysResolvesClientRawPublicKeys::new(
                me.key.clone(),
            )));
        let name = ServerName::IpAddress(address.ip().into());
        let mut tls = StreamOwned::new(ClientConnection::new(Arc::new(config), name)?, stream);
        handshake(|| tls.conn.complete_io(&mut tls.sock).map(|_| !tls.conn.is_handshaking()))?;
        Ok(Self { tls: Tls::Phone(Box::new(tls)), peer: key.to_owned() })
    }

    pub fn send(&mut self, message: &impl Serialize) -> Result<()> {
        let bytes = serde_json::to_vec(message)?;
        ensure!(bytes.len() <= MAX_MESSAGE, "the message is too long");
        self.write_all(&u32::try_from(bytes.len())?.to_be_bytes())?;
        self.write_all(&bytes)?;
        Ok(self.flush()?)
    }

    /// The next message, unless `gone` ends the wait or the other side is silent for too long.
    pub fn receive<T: DeserializeOwned>(&mut self, gone: &dyn Fn() -> bool) -> Result<T> {
        let mut length = [0; 4];
        self.fill(&mut length, gone)?;
        let length = u32::from_be_bytes(length) as usize;
        ensure!(length <= MAX_MESSAGE, "the message is too long");
        let mut bytes = vec![0; length];
        self.fill(&mut bytes, gone)?;
        serde_json::from_slice(&bytes).context("NEWER_NUZKY: reading what the other device said")
    }

    pub fn fill(&mut self, buffer: &mut [u8], gone: &dyn Fn() -> bool) -> Result<()> {
        let mut at = 0;
        let mut heard = Instant::now();
        while at < buffer.len() {
            match self.read(&mut buffer[at..]) {
                Ok(0) => bail!("GONE: the other device closed the connection"),
                Ok(read) => {
                    at += read;
                    heard = Instant::now();
                }
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    ensure!(!gone(), "GONE: stopped");
                    ensure!(heard.elapsed() < SILENCE, "GONE: the other device went silent");
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error).context("GONE: the connection ended"),
            }
        }
        Ok(())
    }
}

fn handshake(mut step: impl FnMut() -> std::io::Result<bool>) -> Result<()> {
    let until = Instant::now() + 2 * CONNECT;
    loop {
        match step() {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(error) => return Err(error).context("the other device did not prove itself"),
        }
        ensure!(Instant::now() < until, "the other device did not answer in time");
    }
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match &mut self.tls {
            Tls::Phone(tls) => tls.read(buffer),
            Tls::Computer(tls) => tls.read(buffer),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match &mut self.tls {
            Tls::Phone(tls) => tls.write(bytes),
            Tls::Computer(tls) => tls.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.tls {
            Tls::Phone(tls) => tls.flush(),
            Tls::Computer(tls) => tls.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn only_devices_the_account_names_reach_each_other() {
        let (computer, phone, stranger) =
            (Identity::new().unwrap(), Identity::new().unwrap(), Identity::new().unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let known = phone.fingerprint.clone();
        let config = server(&computer, move |key| key == known).unwrap();
        let answering = std::thread::spawn(move || {
            let mut met = Vec::new();
            for _ in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                let told = Wire::accept(stream, config.clone()).and_then(|mut wire| {
                    let said: String = wire.receive(&|| false)?;
                    wire.send(&format!("{said} back"))?;
                    Ok(wire.peer.clone())
                });
                met.push(told.ok());
            }
            met
        });
        let talk = |me: &Identity, key: &str| {
            let mut wire = Wire::connect(address, me, key)?;
            wire.send(&"hello")?;
            wire.receive::<String>(&|| false)
        };
        assert_eq!(talk(&phone, &computer.fingerprint).unwrap(), "hello back");
        assert!(talk(&stranger, &computer.fingerprint).is_err());
        assert!(talk(&phone, &stranger.fingerprint).is_err());
        assert_eq!(answering.join().unwrap(), [Some(phone.fingerprint), None, None]);
    }
}
